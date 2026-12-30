package com.didalike.app

import android.Manifest
import android.content.ContentResolver
import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager
import android.provider.CalendarContract.Calendars
import android.provider.CalendarContract.Events
import android.provider.CalendarContract.Reminders
import android.util.Log
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.security.MessageDigest

object CalendarSyncManager {
    private const val TAG = "CalendarSyncManager"
    private const val PREFS_NAME = "faro_calendar_sync"
    private const val KEY_EVENT_HASHES = "event_hashes_json"
    private const val URI_PREFIX = "faro://occ/"

    private data class WritableCalendar(
        val id: Long,
        val displayName: String,
        val accountName: String,
        val isPrimary: Boolean,
    )

    private data class ExistingFaroEvent(
        val id: Long,
        val calendarId: Long,
        val customAppUri: String,
    )

    fun hasCalendarPermissions(context: Context): Boolean {
        val appCtx = context.applicationContext
        val readGranted = ContextCompat.checkSelfPermission(
            appCtx,
            Manifest.permission.READ_CALENDAR,
        ) == PackageManager.PERMISSION_GRANTED
        val writeGranted = ContextCompat.checkSelfPermission(
            appCtx,
            Manifest.permission.WRITE_CALENDAR,
        ) == PackageManager.PERMISSION_GRANTED
        return readGranted && writeGranted
    }

    fun listWritableCalendarsJson(context: Context): String {
        val appCtx = context.applicationContext
        if (!hasCalendarPermissions(appCtx)) {
            return "[]"
        }
        return try {
            val calendars = queryWritableCalendars(appCtx.contentResolver)
            val arr = JSONArray()
            for (cal in calendars) {
                arr.put(
                    JSONObject()
                        .put("id", cal.id)
                        .put("displayName", cal.displayName)
                        .put("accountName", cal.accountName)
                        .put("isPrimary", cal.isPrimary),
                )
            }
            arr.toString()
        } catch (sec: SecurityException) {
            Log.w(TAG, "Calendar permission revoked while listing calendars", sec)
            "[]"
        } catch (err: Throwable) {
            Log.e(TAG, "Failed to list writable calendars", err)
            "[]"
        }
    }

    @Synchronized
    fun syncNow(context: Context) {
        val appCtx = context.applicationContext
        val payload = DidaNativeBridge.listCalendarSyncEvents(appCtx) ?: return
        val prefs = appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val resolver = appCtx.contentResolver

        try {
            if (!payload.enabled) {
                if (!hasCalendarPermissions(appCtx)) {
                    return
                }
                deleteAllOwnedEvents(resolver, appCtx.packageName)
                prefs.edit().clear().apply()
                return
            }

            if (!hasCalendarPermissions(appCtx)) {
                return
            }

            val writableCalendars = queryWritableCalendars(resolver)
            val targetCalendar = resolveTargetCalendar(writableCalendars, payload.calendarId)
            if (targetCalendar == null) {
                Log.w(TAG, "No visible writable calendar available; skipping sync")
                return
            }

            val existingByUri = mutableMapOf<String, ExistingFaroEvent>()
            val duplicateIdsToDelete = mutableListOf<Long>()
            queryExistingOwnedEvents(resolver, appCtx.packageName).forEach { ev ->
                if (ev.customAppUri.isEmpty() || existingByUri.containsKey(ev.customAppUri)) {
                    duplicateIdsToDelete.add(ev.id)
                } else {
                    existingByUri[ev.customAppUri] = ev
                }
            }
            for (dupId in duplicateIdsToDelete) {
                deleteOwnedEventById(resolver, dupId, appCtx.packageName)
            }

            val storedHashes = readHashes(prefs.getString(KEY_EVENT_HASHES, null))
            val nextHashes = JSONObject()
            val projectedUris = mutableSetOf<String>()

            for (ev in payload.events) {
                val uri = "$URI_PREFIX${ev.occKey}"
                projectedUris.add(uri)
                val effectiveTz = if (ev.isAllDay) "UTC" else ev.timezone.ifBlank { DidaNativeBridge.systemTz() }
                val hash = computeEventHash(targetCalendar.id, ev, effectiveTz)
                val existing = existingByUri[uri]

                when {
                    existing != null &&
                        existing.calendarId == targetCalendar.id &&
                        storedHashes[uri] == hash -> {
                        nextHashes.put(uri, hash)
                    }

                    existing != null && existing.calendarId != targetCalendar.id -> {
                        deleteOwnedEventById(resolver, existing.id, appCtx.packageName)
                        val newId = insertOwnedEvent(resolver, appCtx.packageName, targetCalendar.id, uri, ev, effectiveTz)
                        if (newId != null) {
                            replaceReminders(resolver, newId, ev.reminderOffsetsMinutes)
                            nextHashes.put(uri, hash)
                        }
                    }

                    existing != null -> {
                        val updated = updateOwnedEvent(resolver, appCtx.packageName, existing.id, targetCalendar.id, uri, ev, effectiveTz)
                        val resolvedId = if (updated) {
                            existing.id
                        } else {
                            insertOwnedEvent(resolver, appCtx.packageName, targetCalendar.id, uri, ev, effectiveTz)
                        }
                        if (resolvedId != null) {
                            replaceReminders(resolver, resolvedId, ev.reminderOffsetsMinutes)
                            nextHashes.put(uri, hash)
                        }
                    }

                    else -> {
                        val newId = insertOwnedEvent(resolver, appCtx.packageName, targetCalendar.id, uri, ev, effectiveTz)
                        if (newId != null) {
                            replaceReminders(resolver, newId, ev.reminderOffsetsMinutes)
                            nextHashes.put(uri, hash)
                        }
                    }
                }
            }

            // Delete ONLY Faro-owned events whose CUSTOM_APP_URI is no longer projected.
            for ((uri, existing) in existingByUri) {
                if (uri !in projectedUris) {
                    deleteOwnedEventById(resolver, existing.id, appCtx.packageName)
                }
            }

            prefs.edit().putString(KEY_EVENT_HASHES, nextHashes.toString()).apply()
        } catch (sec: SecurityException) {
            Log.w(TAG, "Calendar permission revoked during sync", sec)
        } catch (err: Throwable) {
            Log.e(TAG, "Calendar sync failed", err)
        }
    }

    private fun queryWritableCalendars(resolver: ContentResolver): List<WritableCalendar> {
        val projection = arrayOf(
            Calendars._ID,
            Calendars.CALENDAR_DISPLAY_NAME,
            Calendars.ACCOUNT_NAME,
            Calendars.IS_PRIMARY,
        )
        val selection = "${Calendars.VISIBLE} = 1 AND ${Calendars.CALENDAR_ACCESS_LEVEL} >= ?"
        val selectionArgs = arrayOf(Calendars.CAL_ACCESS_CONTRIBUTOR.toString())
        val list = mutableListOf<WritableCalendar>()
        resolver.query(
            Calendars.CONTENT_URI,
            projection,
            selection,
            selectionArgs,
            "${Calendars.IS_PRIMARY} DESC, ${Calendars._ID} ASC",
        )?.use { cursor ->
            val idIdx = cursor.getColumnIndexOrThrow(Calendars._ID)
            val nameIdx = cursor.getColumnIndexOrThrow(Calendars.CALENDAR_DISPLAY_NAME)
            val acctIdx = cursor.getColumnIndexOrThrow(Calendars.ACCOUNT_NAME)
            val primaryIdx = cursor.getColumnIndexOrThrow(Calendars.IS_PRIMARY)
            while (cursor.moveToNext()) {
                list.add(
                    WritableCalendar(
                        id = cursor.getLong(idIdx),
                        displayName = cursor.getString(nameIdx).orEmpty(),
                        accountName = cursor.getString(acctIdx).orEmpty(),
                        isPrimary = cursor.getInt(primaryIdx) == 1,
                    ),
                )
            }
        }
        return list
    }

    private fun resolveTargetCalendar(
        writable: List<WritableCalendar>,
        preferredId: Long?,
    ): WritableCalendar? {
        if (writable.isEmpty()) return null
        if (preferredId != null) {
            writable.firstOrNull { it.id == preferredId }?.let { return it }
        }
        return writable.firstOrNull { it.isPrimary } ?: writable.first()
    }

    private fun queryExistingOwnedEvents(
        resolver: ContentResolver,
        packageName: String,
    ): List<ExistingFaroEvent> {
        val projection = arrayOf(
            Events._ID,
            Events.CALENDAR_ID,
            Events.CUSTOM_APP_URI,
        )
        val selection = "${Events.CUSTOM_APP_PACKAGE} = ? AND (${Events.DELETED} IS NULL OR ${Events.DELETED} = 0)"
        val selectionArgs = arrayOf(packageName)
        val result = mutableListOf<ExistingFaroEvent>()
        resolver.query(
            Events.CONTENT_URI,
            projection,
            selection,
            selectionArgs,
            null,
        )?.use { cursor ->
            val idIdx = cursor.getColumnIndexOrThrow(Events._ID)
            val calIdx = cursor.getColumnIndexOrThrow(Events.CALENDAR_ID)
            val uriIdx = cursor.getColumnIndexOrThrow(Events.CUSTOM_APP_URI)
            while (cursor.moveToNext()) {
                result.add(
                    ExistingFaroEvent(
                        id = cursor.getLong(idIdx),
                        calendarId = cursor.getLong(calIdx),
                        customAppUri = cursor.getString(uriIdx).orEmpty(),
                    ),
                )
            }
        }
        return result
    }

    private fun buildEventContentValues(
        packageName: String,
        calendarId: Long,
        uri: String,
        ev: CalendarSyncEvent,
        effectiveTz: String,
    ): ContentValues {
        return ContentValues().apply {
            put(Events.CALENDAR_ID, calendarId)
            put(Events.TITLE, ev.title)
            put(Events.DESCRIPTION, ev.description)
            put(Events.DTSTART, ev.startMs)
            put(Events.DTEND, ev.endMs)
            put(Events.ALL_DAY, if (ev.isAllDay) 1 else 0)
            put(Events.EVENT_TIMEZONE, effectiveTz)
            put(Events.CUSTOM_APP_PACKAGE, packageName)
            put(Events.CUSTOM_APP_URI, uri)
            put(Events.HAS_ALARM, if (ev.reminderOffsetsMinutes.isNotEmpty()) 1 else 0)
        }
    }

    private fun insertOwnedEvent(
        resolver: ContentResolver,
        packageName: String,
        calendarId: Long,
        uri: String,
        ev: CalendarSyncEvent,
        effectiveTz: String,
    ): Long? {
        val values = buildEventContentValues(packageName, calendarId, uri, ev, effectiveTz)
        val insertedUri = resolver.insert(Events.CONTENT_URI, values) ?: return null
        return insertedUri.lastPathSegment?.toLongOrNull()
    }

    private fun updateOwnedEvent(
        resolver: ContentResolver,
        packageName: String,
        eventId: Long,
        calendarId: Long,
        uri: String,
        ev: CalendarSyncEvent,
        effectiveTz: String,
    ): Boolean {
        val values = buildEventContentValues(packageName, calendarId, uri, ev, effectiveTz)
        val rows = resolver.update(
            Events.CONTENT_URI,
            values,
            "${Events._ID} = ? AND ${Events.CUSTOM_APP_PACKAGE} = ?",
            arrayOf(eventId.toString(), packageName),
        )
        return rows > 0
    }

    private fun deleteOwnedEventById(
        resolver: ContentResolver,
        eventId: Long,
        packageName: String,
    ) {
        resolver.delete(
            Events.CONTENT_URI,
            "${Events._ID} = ? AND ${Events.CUSTOM_APP_PACKAGE} = ?",
            arrayOf(eventId.toString(), packageName),
        )
    }

    private fun deleteAllOwnedEvents(
        resolver: ContentResolver,
        packageName: String,
    ) {
        resolver.delete(
            Events.CONTENT_URI,
            "${Events.CUSTOM_APP_PACKAGE} = ?",
            arrayOf(packageName),
        )
    }

    private fun replaceReminders(
        resolver: ContentResolver,
        eventId: Long,
        offsetsMinutes: List<Int>,
    ) {
        resolver.delete(
            Reminders.CONTENT_URI,
            "${Reminders.EVENT_ID} = ?",
            arrayOf(eventId.toString()),
        )
        for (offset in offsetsMinutes.distinct()) {
            val values = ContentValues().apply {
                put(Reminders.EVENT_ID, eventId)
                put(Reminders.METHOD, Reminders.METHOD_ALERT)
                put(Reminders.MINUTES, offset.coerceAtLeast(0))
            }
            resolver.insert(Reminders.CONTENT_URI, values)
        }
    }

    private fun computeEventHash(
        calendarId: Long,
        ev: CalendarSyncEvent,
        effectiveTz: String,
    ): String {
        val offsetsArr = JSONArray()
        ev.reminderOffsetsMinutes.distinct().sorted().forEach { offsetsArr.put(it) }
        val canonical = JSONObject()
            .put("calendarId", calendarId)
            .put("title", ev.title)
            .put("description", ev.description)
            .put("startMs", ev.startMs)
            .put("endMs", ev.endMs)
            .put("isAllDay", ev.isAllDay)
            .put("timezone", effectiveTz)
            .put("reminderOffsetsMinutes", offsetsArr)
            .toString()
        val digest = MessageDigest.getInstance("SHA-256").digest(canonical.toByteArray(Charsets.UTF_8))
        return digest.joinToString("") { "%02x".format(it) }
    }

    private fun readHashes(raw: String?): Map<String, String> {
        if (raw.isNullOrBlank()) return emptyMap()
        return try {
            val obj = JSONObject(raw)
            val map = mutableMapOf<String, String>()
            val keys = obj.keys()
            while (keys.hasNext()) {
                val k = keys.next()
                map[k] = obj.optString(k)
            }
            map
        } catch (_: Throwable) {
            emptyMap()
        }
    }
}
