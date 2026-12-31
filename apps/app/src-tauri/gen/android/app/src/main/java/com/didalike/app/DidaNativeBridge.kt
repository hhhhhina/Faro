package com.didalike.app

import android.content.Context
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

data class UpcomingReminder(
    val fireKey: String,
    val taskId: String,
    val occurrenceKey: String,
    val reminderId: String,
    val title: String,
    val mode: String,
    val fireAtMs: Long,
    val startAt: Long?,
    val startDate: String?,
    val isAllDay: Boolean,
    val snoozeCount: Int,
    val escalatedStrong: Boolean,
    val renderedTitle: String = "",
    val renderedBody: String = "",
)

data class UpcomingResult(
    val policy: String,
    val reminders: List<UpcomingReminder>,
    val androidLocalAlarmEnabled: Boolean = true,
    val snoozePresets: List<Int> = listOf(10, 20, 30, 60),
    val autoEscalateOnSnooze: Boolean = true,
    val defaultFocusMinutes: Int = 25,
    val defaultIcebreakerMinutes: Int = 5,
    val strongSoundPreset: String = "alarm_pulse",
    val customSoundFile: String? = null,
    val soundVolume: Double = 0.8,
)

data class DeviceReminderSettingsSnapshot(
    val policy: String,
    val androidLocalAlarmEnabled: Boolean,
    val androidCalendarSyncEnabled: Boolean,
    val androidCalendarId: Long?,
    val androidCalendarReminderMinutes: Int,
    val androidCalendarSyncAllDay: Boolean,
    val androidCalendarSyncHorizonDays: Int,
    val strongSoundPreset: String,
    val customSoundFile: String?,
    val soundVolume: Double,
)

data class CalendarSyncEvent(
    val occKey: String,
    val taskId: String,
    val occurrenceKey: String,
    val title: String,
    val renderedTitle: String,
    val renderedBody: String,
    val description: String,
    val startMs: Long,
    val endMs: Long,
    val isAllDay: Boolean,
    val timezone: String,
    val reminderOffsetsMinutes: List<Int>,
)

data class CalendarSyncPayload(
    val enabled: Boolean,
    val calendarId: Long?,
    val syncAllDay: Boolean,
    val horizonDays: Int,
    val events: List<CalendarSyncEvent>,
)

data class WidgetTaskItem(
    val id: String,
    val title: String,
    val priority: Int,
    val isOverdue: Boolean,
    val timeLabel: String?,
    val isRecurring: Boolean,
    val occurrenceKey: String?,
)

data class TodayWidgetSnapshot(
    val date: String,
    val overdueCount: Int,
    val todayCount: Int,
    val doneTodayCount: Int,
    val items: List<WidgetTaskItem>,
)

data class WidgetCalendarDay(
    val date: String,
    val dayNum: Int,
    val weekday: String,
    val count: Int,
    val titles: List<String>,
)

data class CalendarWidgetSnapshot(
    val date: String,
    val monthLabel: String,
    val days: List<WidgetCalendarDay>,
)

data class WidgetHabitItem(
    val id: String,
    val name: String,
    val section: String,
    val todayCount: Int,
    val targetCount: Int,
    val completed: Boolean,
    val currentStreak: Int,
)

data class HabitsWidgetSnapshot(
    val date: String,
    val completedCount: Int,
    val totalCount: Int,
    val items: List<WidgetHabitItem>,
)

data class LanSyncSummary(
    val paired: Boolean,
    val pushedOps: Int?,
    val pulledOps: Int?,
    val appliedOps: Int,
    val latestHostSeq: Long?,
)

data class LanClientStatus(
    val paired: Boolean,
    val hostDeviceId: String?,
    val hostAddr: String?,
)

data class WishSummarySnapshot(
    val spendBalance: Long,
    val dreamBalance: Long,
    val pendingHoldBalance: Long,
    val wipOpenCount: Int,
    val wipOverloaded: Boolean,
    val t3ProgressPct: Int,
    val lockedT3Title: String?,
)

data class WipStatusSnapshot(
    val wipOpenCount: Int,
    val wipOverloaded: Boolean,
    val pendingHoldBalance: Long,
)

object DidaNativeBridge {
    private const val TAG = "DidaNativeBridge"

    @Volatile
    private var loaded: Boolean = false

    @Volatile
    private var loadError: Throwable? = null

    init {
        ensureLoaded()
    }

    @Synchronized
    fun ensureLoaded(): Boolean {
        if (loaded) return true
        return try {
            System.loadLibrary("dida_app_lib")
            loaded = true
            loadError = null
            true
        } catch (err: UnsatisfiedLinkError) {
            loadError = err
            Log.e(TAG, "Failed to load libdida_app_lib.so", err)
            false
        }
    }

    /**
     * Must match Tauri Android's `app.path().app_data_dir()?.join("dida.db")`,
     * which resolves to `<context.dataDir>/dida.db` (API 26+).
     */
    fun resolveDbPath(context: Context): String {
        val dir = context.applicationContext.dataDir
        if (!dir.exists()) {
            dir.mkdirs()
        }
        return File(dir, "dida.db").absolutePath
    }

    fun systemTz(): String {
        val raw = TimeZone.getDefault().id.orEmpty().trim()
        if (raw.contains("/") || raw == "UTC" || raw == "GMT") {
            return raw
        }
        val offsetMatch = Regex("^(?:GMT|UTC)([+-])(\\d{1,2})(?::?(\\d{2}))?$").matchEntire(raw)
        if (offsetMatch != null) {
            val sign = offsetMatch.groupValues[1]
            val hours = offsetMatch.groupValues[2].toIntOrNull() ?: 0
            val mins = offsetMatch.groupValues[3].toIntOrNull() ?: 0
            if (sign == "+" && hours == 8 && mins == 0) return "Asia/Shanghai"
            if (hours == 0 && mins == 0) return "UTC"
        }
        return "UTC"
    }

    fun todayDateString(): String {
        val fmt = SimpleDateFormat("yyyy-MM-dd", Locale.US)
        fmt.timeZone = TimeZone.getDefault()
        return fmt.format(Date())
    }

    // All 22 JNI symbols matching crates/dida-ffi/src/lib.rs exactly.
    @JvmStatic external fun nativeInit(dbPath: String): String
    @JvmStatic external fun nativeListUpcomingReminders(dbPath: String, horizonMs: Long, tz: String): String
    @JvmStatic external fun nativeMarkReminderFired(dbPath: String, fireKey: String, taskId: String, occKey: String, reminderId: String, firedAtMs: Long): String
    @JvmStatic external fun nativeSnoozeReminder(dbPath: String, fireKey: String, taskId: String, occKey: String, reminderId: String, minutes: Long): String
    @JvmStatic external fun nativeDismissReminder(dbPath: String, fireKey: String, taskId: String, occKey: String, reminderId: String, dismissedAtMs: Long): String
    @JvmStatic external fun nativeCompleteTaskOrOccurrence(dbPath: String, taskId: String, occKey: String, tz: String): String
    @JvmStatic external fun nativeStartFocusFromReminder(dbPath: String, fireKey: String, taskId: String, occKey: String, reminderId: String, title: String): String
    @JvmStatic external fun nativeWidgetTodaySnapshot(dbPath: String, date: String, tz: String): String
    @JvmStatic external fun nativeWidgetCalendarSnapshot(dbPath: String, date: String, tz: String): String
    @JvmStatic external fun nativeWidgetHabitsSnapshot(dbPath: String, date: String): String
    @JvmStatic external fun nativeHabitCheckin(dbPath: String, habitId: String, date: String, delta: Int): String
    @JvmStatic external fun nativeQuickAddTask(dbPath: String, raw: String, tz: String): String
    @JvmStatic external fun nativeGetDeviceReminderPolicy(dbPath: String): String
    @JvmStatic external fun nativeSetDeviceReminderPolicy(dbPath: String, policy: String): String
    @JvmStatic external fun nativeLanSyncOnce(dbPath: String): String
    @JvmStatic external fun nativeGetLanClientStatus(dbPath: String): String
    @JvmStatic external fun nativeGetWishSummaryJson(dbPath: String, todayDate: String): String
    @JvmStatic external fun nativeStartIcebreaker5m(dbPath: String, taskId: String, title: String): String
    @JvmStatic external fun nativeDiagnoseTask(dbPath: String, taskId: String, action: String, detail: String): String
    @JvmStatic external fun nativeGetWipStatus(dbPath: String, todayDate: String): String
    @JvmStatic external fun nativeGetDeviceReminderSettingsJson(dbPath: String): String
    @JvmStatic external fun nativeListCalendarSyncEventsJson(dbPath: String, horizonDays: Long, tz: String): String

    private inline fun callJsonData(block: () -> String): JSONObject? {
        if (!ensureLoaded()) {
            Log.w(TAG, "Native bridge unavailable: ${loadError?.message}")
            return null
        }
        return try {
            val raw = block()
            val root = JSONObject(raw)
            if (!root.optBoolean("ok", false)) {
                Log.w(TAG, "Native bridge returned error: ${root.optString("error")}")
                null
            } else {
                root.optJSONObject("data")
            }
        } catch (err: Throwable) {
            Log.e(TAG, "Native bridge invocation failed", err)
            null
        }
    }

    private fun JSONObject.optStringOrNull(key: String): String? {
        if (isNull(key)) return null
        return optString(key).takeIf { it.isNotEmpty() }
    }

    private fun JSONObject.optLongOrNull(key: String): Long? {
        if (isNull(key) || !has(key)) return null
        return optLong(key)
    }

    private fun JSONObject.optIntOrNull(key: String): Int? {
        if (isNull(key) || !has(key)) return null
        return optInt(key)
    }

    fun initDb(context: Context): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData { nativeInit(dbPath) } != null
    }

    fun listUpcomingReminders(
        context: Context,
        horizonMs: Long = 14L * 24L * 3600_000L,
        tz: String = systemTz(),
    ): UpcomingResult? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeListUpcomingReminders(dbPath, horizonMs, tz) }
            ?: return null
        val policy = data.optString("policy", "all")
        val androidLocalAlarmEnabled = data.optBoolean("android_local_alarm_enabled", true)
        val presetsArr = data.optJSONArray("snooze_presets")
        val parsedPresets = mutableListOf<Int>()
        if (presetsArr != null) {
            for (i in 0 until presetsArr.length()) {
                val mins = presetsArr.optInt(i, 0)
                if (mins > 0 && mins !in parsedPresets) {
                    parsedPresets.add(mins)
                }
            }
        }
        val snoozePresets = parsedPresets.take(6).ifEmpty { listOf(10, 20, 30, 60) }
        val autoEscalateOnSnooze = data.optBoolean("auto_escalate_on_snooze", true)
        val defaultFocusMinutes = data.optInt("default_focus_minutes", 25).coerceIn(5, 180)
        val defaultIcebreakerMinutes = data.optInt("default_icebreaker_minutes", 5).coerceIn(1, 30)
        val strongSoundPreset = data.optString("strong_sound_preset", "alarm_pulse")
            .ifBlank { "alarm_pulse" }
        val customSoundFile = data.optStringOrNull("custom_sound_file")
        val rawVolume = data.optDouble("sound_volume", 0.8)
        val soundVolume = if (rawVolume.isFinite()) rawVolume.coerceIn(0.0, 1.0) else 0.8

        val arr = data.optJSONArray("reminders")
        val items = mutableListOf<UpcomingReminder>()
        if (arr != null) {
            for (i in 0 until arr.length()) {
                val obj = arr.optJSONObject(i) ?: continue
                items.add(
                    UpcomingReminder(
                        fireKey = obj.optString("fire_key"),
                        taskId = obj.optString("task_id"),
                        occurrenceKey = obj.optString("occurrence_key"),
                        reminderId = obj.optString("reminder_id"),
                        title = obj.optString("title"),
                        mode = obj.optString("mode", "soft"),
                        fireAtMs = obj.optLong("fire_at_ms"),
                        startAt = obj.optLongOrNull("start_at"),
                        startDate = obj.optStringOrNull("start_date"),
                        isAllDay = obj.optBoolean("is_all_day", false),
                        snoozeCount = obj.optInt("snooze_count", 0),
                        escalatedStrong = obj.optBoolean("escalated_strong", false),
                        renderedTitle = obj.optString("rendered_title"),
                        renderedBody = obj.optString("rendered_body"),
                    ),
                )
            }
        }
        return UpcomingResult(
            policy = policy,
            reminders = items,
            androidLocalAlarmEnabled = androidLocalAlarmEnabled,
            snoozePresets = snoozePresets,
            autoEscalateOnSnooze = autoEscalateOnSnooze,
            defaultFocusMinutes = defaultFocusMinutes,
            defaultIcebreakerMinutes = defaultIcebreakerMinutes,
            strongSoundPreset = strongSoundPreset,
            customSoundFile = customSoundFile,
            soundVolume = soundVolume,
        )
    }

    fun getDeviceReminderSettings(context: Context): DeviceReminderSettingsSnapshot? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeGetDeviceReminderSettingsJson(dbPath) } ?: return null
        val rawVol = data.optDouble("sound_volume", 0.8)
        return DeviceReminderSettingsSnapshot(
            policy = data.optString("policy", "all"),
            androidLocalAlarmEnabled = data.optBoolean("android_local_alarm_enabled", true),
            androidCalendarSyncEnabled = data.optBoolean("android_calendar_sync_enabled", false),
            androidCalendarId = data.optLongOrNull("android_calendar_id"),
            androidCalendarReminderMinutes = data.optInt("android_calendar_reminder_minutes", 10).coerceIn(0, 1440),
            androidCalendarSyncAllDay = data.optBoolean("android_calendar_sync_all_day", true),
            androidCalendarSyncHorizonDays = data.optInt("android_calendar_sync_horizon_days", 30).coerceIn(7, 90),
            strongSoundPreset = data.optString("strong_sound_preset", "alarm_pulse").ifBlank { "alarm_pulse" },
            customSoundFile = data.optStringOrNull("custom_sound_file"),
            soundVolume = if (rawVol.isFinite()) rawVol.coerceIn(0.0, 1.0) else 0.8,
        )
    }

    fun listCalendarSyncEvents(
        context: Context,
        horizonDays: Long = 0L,
        tz: String = systemTz(),
    ): CalendarSyncPayload? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeListCalendarSyncEventsJson(dbPath, horizonDays, tz) }
            ?: return null
        val arr = data.optJSONArray("events")
        val events = mutableListOf<CalendarSyncEvent>()
        if (arr != null) {
            for (i in 0 until arr.length()) {
                val obj = arr.optJSONObject(i) ?: continue
                val offsetsArr = obj.optJSONArray("reminder_offsets_minutes")
                val offsets = mutableListOf<Int>()
                if (offsetsArr != null) {
                    for (j in 0 until offsetsArr.length()) {
                        offsets.add(offsetsArr.optInt(j, 0).coerceAtLeast(0))
                    }
                }
                events.add(
                    CalendarSyncEvent(
                        occKey = obj.optString("occ_key"),
                        taskId = obj.optString("task_id"),
                        occurrenceKey = obj.optString("occurrence_key"),
                        title = obj.optString("title"),
                        renderedTitle = obj.optString("rendered_title"),
                        renderedBody = obj.optString("rendered_body"),
                        description = obj.optString("description"),
                        startMs = obj.optLong("start_ms"),
                        endMs = obj.optLong("end_ms"),
                        isAllDay = obj.optBoolean("is_all_day", false),
                        timezone = obj.optString("timezone", "UTC"),
                        reminderOffsetsMinutes = offsets.distinct().sorted(),
                    ),
                )
            }
        }
        return CalendarSyncPayload(
            enabled = data.optBoolean("enabled", false),
            calendarId = data.optLongOrNull("calendar_id"),
            syncAllDay = data.optBoolean("sync_all_day", true),
            horizonDays = data.optInt("horizon_days", 30),
            events = events,
        )
    }

    fun markReminderFired(
        context: Context,
        fireKey: String,
        taskId: String,
        occKey: String,
        reminderId: String,
        firedAtMs: Long = System.currentTimeMillis(),
    ): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData {
            nativeMarkReminderFired(dbPath, fireKey, taskId, occKey, reminderId, firedAtMs)
        } != null
    }

    fun snoozeReminder(
        context: Context,
        fireKey: String,
        taskId: String,
        occKey: String,
        reminderId: String,
        minutes: Long,
    ): Long? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData {
            nativeSnoozeReminder(dbPath, fireKey, taskId, occKey, reminderId, minutes)
        } ?: return null
        return data.optLongOrNull("snooze_until_ms")
    }

    fun dismissReminder(
        context: Context,
        fireKey: String,
        taskId: String,
        occKey: String,
        reminderId: String,
        dismissedAtMs: Long = System.currentTimeMillis(),
    ): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData {
            nativeDismissReminder(dbPath, fireKey, taskId, occKey, reminderId, dismissedAtMs)
        } != null
    }

    fun completeTaskOrOccurrence(
        context: Context,
        taskId: String,
        occKey: String = "",
        tz: String = systemTz(),
    ): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData {
            nativeCompleteTaskOrOccurrence(dbPath, taskId, occKey, tz)
        } != null
    }

    fun startFocusFromReminder(
        context: Context,
        fireKey: String,
        taskId: String,
        occKey: String,
        reminderId: String,
        title: String,
    ): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData {
            nativeStartFocusFromReminder(dbPath, fireKey, taskId, occKey, reminderId, title)
        } != null
    }

    fun widgetTodaySnapshot(
        context: Context,
        date: String = todayDateString(),
        tz: String = systemTz(),
    ): TodayWidgetSnapshot? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeWidgetTodaySnapshot(dbPath, date, tz) } ?: return null
        val arr = data.optJSONArray("items")
        val items = mutableListOf<WidgetTaskItem>()
        if (arr != null) {
            for (i in 0 until arr.length()) {
                val obj = arr.optJSONObject(i) ?: continue
                items.add(
                    WidgetTaskItem(
                        id = obj.optString("id"),
                        title = obj.optString("title"),
                        priority = obj.optInt("priority", 0),
                        isOverdue = obj.optBoolean("is_overdue", false),
                        timeLabel = obj.optStringOrNull("time_label"),
                        isRecurring = obj.optBoolean("is_recurring", false),
                        occurrenceKey = obj.optStringOrNull("occurrence_key"),
                    ),
                )
            }
        }
        return TodayWidgetSnapshot(
            date = data.optString("date", date),
            overdueCount = data.optInt("overdue_count", 0),
            todayCount = data.optInt("today_count", 0),
            doneTodayCount = data.optInt("done_today_count", 0),
            items = items,
        )
    }

    fun widgetCalendarSnapshot(
        context: Context,
        date: String = todayDateString(),
        tz: String = systemTz(),
    ): CalendarWidgetSnapshot? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeWidgetCalendarSnapshot(dbPath, date, tz) } ?: return null
        val arr = data.optJSONArray("days")
        val days = mutableListOf<WidgetCalendarDay>()
        if (arr != null) {
            for (i in 0 until arr.length()) {
                val obj = arr.optJSONObject(i) ?: continue
                val titlesArr = obj.optJSONArray("titles")
                val titles = mutableListOf<String>()
                if (titlesArr != null) {
                    for (j in 0 until titlesArr.length()) {
                        titlesArr.optString(j).takeIf { it.isNotEmpty() }?.let { titles.add(it) }
                    }
                }
                days.add(
                    WidgetCalendarDay(
                        date = obj.optString("date"),
                        dayNum = obj.optInt("day_num", 1),
                        weekday = obj.optString("weekday"),
                        count = obj.optInt("count", 0),
                        titles = titles,
                    ),
                )
            }
        }
        return CalendarWidgetSnapshot(
            date = data.optString("date", date),
            monthLabel = data.optString("month_label"),
            days = days,
        )
    }

    fun widgetHabitsSnapshot(
        context: Context,
        date: String = todayDateString(),
    ): HabitsWidgetSnapshot? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeWidgetHabitsSnapshot(dbPath, date) } ?: return null
        val arr = data.optJSONArray("items")
        val items = mutableListOf<WidgetHabitItem>()
        if (arr != null) {
            for (i in 0 until arr.length()) {
                val obj = arr.optJSONObject(i) ?: continue
                items.add(
                    WidgetHabitItem(
                        id = obj.optString("id"),
                        name = obj.optString("name"),
                        section = obj.optString("section", "anytime"),
                        todayCount = obj.optInt("today_count", 0),
                        targetCount = obj.optInt("target_count", 1),
                        completed = obj.optBoolean("completed", false),
                        currentStreak = obj.optInt("current_streak", 0),
                    ),
                )
            }
        }
        return HabitsWidgetSnapshot(
            date = data.optString("date", date),
            completedCount = data.optInt("completed_count", 0),
            totalCount = data.optInt("total_count", 0),
            items = items,
        )
    }

    fun habitCheckin(
        context: Context,
        habitId: String,
        date: String = todayDateString(),
        delta: Int = 1,
    ): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData { nativeHabitCheckin(dbPath, habitId, date, delta) } != null
    }

    fun quickAddTask(
        context: Context,
        raw: String,
        tz: String = systemTz(),
    ): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData { nativeQuickAddTask(dbPath, raw, tz) } != null
    }

    fun getDeviceReminderPolicy(context: Context): String {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeGetDeviceReminderPolicy(dbPath) } ?: return "all"
        return data.optString("policy", "all")
    }

    fun setDeviceReminderPolicy(context: Context, policy: String): String? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeSetDeviceReminderPolicy(dbPath, policy) } ?: return null
        return data.optString("policy", policy)
    }

    fun lanSyncOnce(context: Context): LanSyncSummary? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeLanSyncOnce(dbPath) } ?: return null
        return LanSyncSummary(
            paired = data.optBoolean("paired", false),
            pushedOps = data.optIntOrNull("pushed_ops"),
            pulledOps = data.optIntOrNull("pulled_ops"),
            appliedOps = data.optInt("applied_ops", 0),
            latestHostSeq = data.optLongOrNull("latest_host_seq"),
        )
    }

    fun getLanClientStatus(context: Context): LanClientStatus {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeGetLanClientStatus(dbPath) }
            ?: return LanClientStatus(paired = false, hostDeviceId = null, hostAddr = null)
        return LanClientStatus(
            paired = data.optBoolean("paired", false),
            hostDeviceId = data.optStringOrNull("host_device_id"),
            hostAddr = data.optStringOrNull("host_addr"),
        )
    }

    fun getWishSummary(
        context: Context,
        todayDate: String = todayDateString(),
    ): WishSummarySnapshot? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeGetWishSummaryJson(dbPath, todayDate) } ?: return null
        val lockedObj = data.optJSONObject("locked_t3_wish")
        return WishSummarySnapshot(
            spendBalance = data.optLong("spend_balance", 0L),
            dreamBalance = data.optLong("dream_balance", 0L),
            pendingHoldBalance = data.optLong("pending_hold_balance", 0L),
            wipOpenCount = data.optInt("wip_open_count", 0),
            wipOverloaded = data.optBoolean("wip_overloaded", false),
            t3ProgressPct = data.optInt("t3_progress_pct", 0),
            lockedT3Title = lockedObj?.optStringOrNull("title"),
        )
    }

    fun startIcebreaker5m(
        context: Context,
        taskId: String,
        title: String,
    ): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData { nativeStartIcebreaker5m(dbPath, taskId, title) } != null
    }

    fun diagnoseTask(
        context: Context,
        taskId: String,
        action: String,
        detail: String = "",
    ): Boolean {
        val dbPath = resolveDbPath(context)
        return callJsonData { nativeDiagnoseTask(dbPath, taskId, action, detail) } != null
    }

    fun getWipStatus(
        context: Context,
        todayDate: String = todayDateString(),
    ): WipStatusSnapshot? {
        val dbPath = resolveDbPath(context)
        val data = callJsonData { nativeGetWipStatus(dbPath, todayDate) } ?: return null
        return WipStatusSnapshot(
            wipOpenCount = data.optInt("wip_open_count", 0),
            wipOverloaded = data.optBoolean("wip_overloaded", false),
            pendingHoldBalance = data.optLong("pending_hold_balance", 0L),
        )
    }
}
