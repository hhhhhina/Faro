package com.didalike.app

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.os.Build
import android.util.Log

object AlarmScheduler {
    private const val TAG = "AlarmScheduler"
    private const val PREFS_NAME = "dida_alarm_prefs"
    private const val KEY_SCHEDULED_KEYS = "scheduled_fire_keys"
    private const val HORIZON_MS = 14L * 24L * 3600_000L
    private const val MAX_SCHEDULED_ALARMS = 32
    private const val REARM_REQUEST_CODE = 900_001
    private const val REARM_MIN_DELAY_MS = 5L * 60_000L
    private const val REARM_FULL_QUEUE_DELAY_MS = 12L * 3600_000L
    private const val REARM_IDLE_DELAY_MS = 24L * 3600_000L

    const val ACTION_RESCHEDULE_ALARMS = "com.didalike.app.ACTION_RESCHEDULE_ALARMS"

    const val CHANNEL_SOFT = "dida_reminder_soft"
    const val CHANNEL_STRONG = "dida_reminder_strong"
    const val CHANNEL_HABITS = "dida_habits"
    const val CHANNEL_SYNC_ONGOING = "dida_sync_ongoing"

    const val EXTRA_FIRE_KEY = "fire_key"
    const val EXTRA_TASK_ID = "task_id"
    const val EXTRA_OCCURRENCE_KEY = "occurrence_key"
    const val EXTRA_REMINDER_ID = "reminder_id"
    const val EXTRA_TITLE = "title"
    const val EXTRA_MODE = "mode"
    const val EXTRA_FIRE_AT_MS = "fire_at_ms"
    const val EXTRA_SNOOZE_COUNT = "snooze_count"
    const val EXTRA_ESCALATED_STRONG = "escalated_strong"
    const val EXTRA_SOFT_ONLY = "soft_only"
    const val EXTRA_RENDERED_TITLE = "rendered_title"
    const val EXTRA_RENDERED_BODY = "rendered_body"
    const val EXTRA_SNOOZE_PRESETS = "snooze_presets"
    const val EXTRA_AUTO_ESCALATE = "auto_escalate"
    const val EXTRA_DEFAULT_FOCUS_MIN = "default_focus_min"
    const val EXTRA_DEFAULT_ICEBREAKER_MIN = "default_icebreaker_min"
    const val EXTRA_STRONG_SOUND_PRESET = "strong_sound_preset"
    const val EXTRA_CUSTOM_SOUND_FILE = "custom_sound_file"
    const val EXTRA_SOUND_VOLUME = "sound_volume"

    fun requestCodeFor(fireKey: String): Int {
        val code = fireKey.hashCode() and 0x7fffffff
        return when (code) {
            0, REARM_REQUEST_CODE -> 1
            else -> code
        }
    }

    fun notificationIdFor(fireKey: String): Int {
        // Reserve 1..9999 for foreground services and fixed system notifications.
        return 10_000 + (fireKey.hashCode() and 0x0fffffff)
    }

    fun ensureChannels(context: Context) {
        val nm = context.getSystemService(NotificationManager::class.java) ?: return

        val softSound = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)
        val softChannel = NotificationChannel(
            CHANNEL_SOFT,
            "任务轻提醒",
            NotificationManager.IMPORTANCE_DEFAULT,
        ).apply {
            description = "普通任务到点提醒，支持一键专注与推迟"
            lockscreenVisibility = Notification.VISIBILITY_PUBLIC
            enableVibration(true)
            if (softSound != null) {
                setSound(
                    softSound,
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_NOTIFICATION)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build(),
                )
            }
        }

        val alarmSound = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)
        val strongChannel = NotificationChannel(
            CHANNEL_STRONG,
            "任务强提醒（闹钟级）",
            NotificationManager.IMPORTANCE_HIGH,
        ).apply {
            description = "重要任务与二次升级提醒，锁屏全屏响铃"
            lockscreenVisibility = Notification.VISIBILITY_PUBLIC
            enableVibration(true)
            setBypassDnd(true)
            if (alarmSound != null) {
                setSound(
                    alarmSound,
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ALARM)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build(),
                )
            }
        }

        val habitsChannel = NotificationChannel(
            CHANNEL_HABITS,
            "习惯打卡",
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = "每日习惯进度与温和提醒"
            lockscreenVisibility = Notification.VISIBILITY_PUBLIC
            setSound(null, null)
        }

        val syncChannel = NotificationChannel(
            CHANNEL_SYNC_ONGOING,
            "日程与 Wi-Fi 同步状态",
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = "低打扰合并通知栏，仅在 Wi-Fi 已配对时保活同步"
            lockscreenVisibility = Notification.VISIBILITY_PUBLIC
            setShowBadge(false)
            setSound(null, null)
        }

        nm.createNotificationChannels(
            listOf(softChannel, strongChannel, habitsChannel, syncChannel),
        )
    }

    @Synchronized
    fun rescheduleAll(context: Context) {
        val appCtx = context.applicationContext
        ensureChannels(appCtx)
        val alarmManager = appCtx.getSystemService(AlarmManager::class.java) ?: return
        val prefs = appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val previousKeys = prefs.getStringSet(KEY_SCHEDULED_KEYS, emptySet())?.toSet() ?: emptySet()

        val upcoming = DidaNativeBridge.listUpcomingReminders(appCtx, horizonMs = HORIZON_MS)
        if (upcoming == null) {
            Log.w(TAG, "Skipping alarm reschedule due to native bridge error; keeping existing alarms")
            return
        }
        if (upcoming.policy == "silent" || !upcoming.androidLocalAlarmEnabled) {
            for (oldKey in previousKeys) {
                cancelAlarmInternal(appCtx, alarmManager, oldKey)
            }
            cancelRearmAlarmInternal(appCtx, alarmManager)
            prefs.edit().putStringSet(KEY_SCHEDULED_KEYS, emptySet()).apply()
            return
        }

        val nowMs = System.currentTimeMillis()
        if (upcoming.reminders.isEmpty()) {
            for (oldKey in previousKeys) {
                cancelAlarmInternal(appCtx, alarmManager, oldKey)
            }
            prefs.edit().putStringSet(KEY_SCHEDULED_KEYS, emptySet()).apply()
            scheduleRearmAlarmInternal(appCtx, alarmManager, nowMs + REARM_IDLE_DELAY_MS)
            return
        }

        val selected = upcoming.reminders
            .sortedBy { it.fireAtMs }
            .take(MAX_SCHEDULED_ALARMS)
        val nextKeys = selected.map { it.fireKey }.toSet()

        // Cancel stale/dismissed/completed reminders that are no longer upcoming.
        for (oldKey in previousKeys) {
            if (oldKey !in nextKeys) {
                cancelAlarmInternal(appCtx, alarmManager, oldKey)
            }
        }

        val showIntent = PendingIntent.getActivity(
            appCtx,
            0,
            Intent(appCtx, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
                putExtra(MainActivity.EXTRA_OPEN_VIEW, "today")
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val scheduledKeys = mutableSetOf<String>()
        for (reminder in selected) {
            val triggerAtMs = maxOf(nowMs + 1_000L, reminder.fireAtMs)
            val intent = Intent(appCtx, AlarmReceiver::class.java).apply {
                action = AlarmReceiver.ACTION_FIRE_REMINDER
                putExtra(EXTRA_FIRE_KEY, reminder.fireKey)
                putExtra(EXTRA_TASK_ID, reminder.taskId)
                putExtra(EXTRA_OCCURRENCE_KEY, reminder.occurrenceKey)
                putExtra(EXTRA_REMINDER_ID, reminder.reminderId)
                putExtra(EXTRA_TITLE, reminder.title)
                putExtra(EXTRA_MODE, reminder.mode)
                putExtra(EXTRA_FIRE_AT_MS, reminder.fireAtMs)
                putExtra(EXTRA_SNOOZE_COUNT, reminder.snoozeCount)
                putExtra(EXTRA_ESCALATED_STRONG, reminder.escalatedStrong)
                putExtra(EXTRA_RENDERED_TITLE, reminder.renderedTitle)
                putExtra(EXTRA_RENDERED_BODY, reminder.renderedBody)
                putExtra(EXTRA_SNOOZE_PRESETS, upcoming.snoozePresets.toIntArray())
                putExtra(EXTRA_AUTO_ESCALATE, upcoming.autoEscalateOnSnooze)
                putExtra(EXTRA_DEFAULT_FOCUS_MIN, upcoming.defaultFocusMinutes)
                putExtra(EXTRA_DEFAULT_ICEBREAKER_MIN, upcoming.defaultIcebreakerMinutes)
                putExtra(EXTRA_STRONG_SOUND_PRESET, upcoming.strongSoundPreset)
                putExtra(EXTRA_CUSTOM_SOUND_FILE, upcoming.customSoundFile.orEmpty())
                putExtra(EXTRA_SOUND_VOLUME, upcoming.soundVolume)
            }
            val pending = PendingIntent.getBroadcast(
                appCtx,
                requestCodeFor(reminder.fireKey),
                intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )

            val isStrong = (reminder.mode == "strong" || reminder.escalatedStrong) &&
                upcoming.policy != "soft_only"

            try {
                if (isStrong) {
                    alarmManager.setAlarmClock(
                        AlarmManager.AlarmClockInfo(triggerAtMs, showIntent),
                        pending,
                    )
                } else {
                    val canExact = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                        alarmManager.canScheduleExactAlarms()
                    } else {
                        true
                    }
                    if (canExact) {
                        alarmManager.setExactAndAllowWhileIdle(
                            AlarmManager.RTC_WAKEUP,
                            triggerAtMs,
                            pending,
                        )
                    } else {
                        alarmManager.setAndAllowWhileIdle(
                            AlarmManager.RTC_WAKEUP,
                            triggerAtMs,
                            pending,
                        )
                    }
                }
                scheduledKeys.add(reminder.fireKey)
            } catch (sec: SecurityException) {
                Log.w(TAG, "Exact alarm denied for ${reminder.fireKey}, falling back", sec)
                try {
                    alarmManager.setAndAllowWhileIdle(
                        AlarmManager.RTC_WAKEUP,
                        triggerAtMs,
                        pending,
                    )
                    scheduledKeys.add(reminder.fireKey)
                } catch (err: Throwable) {
                    Log.e(TAG, "Fallback alarm schedule failed for ${reminder.fireKey}", err)
                }
            }
        }

        prefs.edit().putStringSet(KEY_SCHEDULED_KEYS, scheduledKeys).apply()

        val rearmAtMs = if (upcoming.reminders.size >= MAX_SCHEDULED_ALARMS) {
            val lastScheduledFireAtMs = selected.last().fireAtMs
            maxOf(
                nowMs + REARM_MIN_DELAY_MS,
                minOf(nowMs + REARM_FULL_QUEUE_DELAY_MS, lastScheduledFireAtMs),
            )
        } else {
            nowMs + REARM_IDLE_DELAY_MS
        }
        scheduleRearmAlarmInternal(appCtx, alarmManager, rearmAtMs)
    }

    private fun scheduleRearmAlarmInternal(
        context: Context,
        alarmManager: AlarmManager,
        rearmAtMs: Long,
    ) {
        val intent = Intent(context, AlarmReceiver::class.java).apply {
            action = ACTION_RESCHEDULE_ALARMS
        }
        val pending = PendingIntent.getBroadcast(
            context,
            REARM_REQUEST_CODE,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        try {
            alarmManager.setAndAllowWhileIdle(
                AlarmManager.RTC_WAKEUP,
                rearmAtMs,
                pending,
            )
        } catch (err: Throwable) {
            Log.w(TAG, "Failed to schedule self-renewing alarm re-arm", err)
        }
    }

    private fun cancelRearmAlarmInternal(
        context: Context,
        alarmManager: AlarmManager,
    ) {
        val intent = Intent(context, AlarmReceiver::class.java).apply {
            action = ACTION_RESCHEDULE_ALARMS
        }
        val pending = PendingIntent.getBroadcast(
            context,
            REARM_REQUEST_CODE,
            intent,
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        )
        if (pending != null) {
            alarmManager.cancel(pending)
            pending.cancel()
        }
    }

    fun cancelAlarm(context: Context, fireKey: String) {
        val appCtx = context.applicationContext
        val alarmManager = appCtx.getSystemService(AlarmManager::class.java) ?: return
        cancelAlarmInternal(appCtx, alarmManager, fireKey)
        val prefs = appCtx.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val current = prefs.getStringSet(KEY_SCHEDULED_KEYS, emptySet())?.toMutableSet() ?: mutableSetOf()
        if (current.remove(fireKey)) {
            prefs.edit().putStringSet(KEY_SCHEDULED_KEYS, current).apply()
        }
    }

    private fun cancelAlarmInternal(
        context: Context,
        alarmManager: AlarmManager,
        fireKey: String,
    ) {
        val intent = Intent(context, AlarmReceiver::class.java).apply {
            action = AlarmReceiver.ACTION_FIRE_REMINDER
        }
        val pending = PendingIntent.getBroadcast(
            context,
            requestCodeFor(fireKey),
            intent,
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        )
        if (pending != null) {
            alarmManager.cancel(pending)
            pending.cancel()
        }
    }
}
