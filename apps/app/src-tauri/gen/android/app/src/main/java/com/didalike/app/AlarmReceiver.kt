package com.didalike.app

import android.Manifest
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == AlarmScheduler.ACTION_RESCHEDULE_ALARMS) {
            val appCtx = context.applicationContext
            val pendingResult = goAsync()
            DidaExecutors.io.execute {
                try {
                    AlarmScheduler.rescheduleAll(appCtx)
                    CalendarSyncManager.syncNow(appCtx)
                    WidgetRefresh.refreshAll(appCtx)
                } finally {
                    pendingResult.finish()
                }
            }
            return
        }
        if (intent.action != ACTION_FIRE_REMINDER) return
        val appCtx = context.applicationContext
        val pendingResult = goAsync()

        val fireKey = intent.getStringExtra(AlarmScheduler.EXTRA_FIRE_KEY).orEmpty()
        val taskId = intent.getStringExtra(AlarmScheduler.EXTRA_TASK_ID).orEmpty()
        val occKey = intent.getStringExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY).orEmpty()
        val reminderId = intent.getStringExtra(AlarmScheduler.EXTRA_REMINDER_ID).orEmpty()
        val title = intent.getStringExtra(AlarmScheduler.EXTRA_TITLE).orEmpty().ifBlank { "任务提醒" }
        val renderedTitle = intent.getStringExtra(AlarmScheduler.EXTRA_RENDERED_TITLE).orEmpty()
        val renderedBody = intent.getStringExtra(AlarmScheduler.EXTRA_RENDERED_BODY).orEmpty()
        val rawMode = intent.getStringExtra(AlarmScheduler.EXTRA_MODE).orEmpty().ifBlank { "soft" }
        val snoozeCount = intent.getIntExtra(AlarmScheduler.EXTRA_SNOOZE_COUNT, 0)
        val rawEscalated = intent.getBooleanExtra(AlarmScheduler.EXTRA_ESCALATED_STRONG, false)
        val snoozePresets = intent.getIntArrayExtra(AlarmScheduler.EXTRA_SNOOZE_PRESETS)
            ?.filter { it > 0 }
            ?.distinct()
            ?.take(6)
            ?.takeIf { it.isNotEmpty() }
            ?: listOf(10, 20, 30, 60)
        val autoEscalate = intent.getBooleanExtra(AlarmScheduler.EXTRA_AUTO_ESCALATE, true)
        val defaultFocusMinutes = intent.getIntExtra(AlarmScheduler.EXTRA_DEFAULT_FOCUS_MIN, 25).coerceIn(5, 180)
        val defaultIcebreakerMinutes = intent.getIntExtra(AlarmScheduler.EXTRA_DEFAULT_ICEBREAKER_MIN, 5).coerceIn(1, 30)
        val intentStrongSoundPreset = intent.getStringExtra(AlarmScheduler.EXTRA_STRONG_SOUND_PRESET).orEmpty().ifBlank { "alarm_pulse" }
        val intentCustomSoundFile = intent.getStringExtra(AlarmScheduler.EXTRA_CUSTOM_SOUND_FILE).orEmpty()
        val intentSoundVolume = intent.getDoubleExtra(AlarmScheduler.EXTRA_SOUND_VOLUME, 0.8)

        if (fireKey.isEmpty()) {
            pendingResult.finish()
            return
        }

        DidaExecutors.io.execute {
            try {
                AlarmScheduler.ensureChannels(appCtx)
                val settings = DidaNativeBridge.getDeviceReminderSettings(appCtx)
                val policy = settings?.policy ?: DidaNativeBridge.getDeviceReminderPolicy(appCtx)
                val localAlarmEnabled = settings?.androidLocalAlarmEnabled ?: true
                if (policy == "silent" || !localAlarmEnabled) {
                    AlarmScheduler.rescheduleAll(appCtx)
                    return@execute
                }
                val strongSoundPreset = if (settings != null) settings.strongSoundPreset else intentStrongSoundPreset
                val customSoundFile = if (settings != null) settings.customSoundFile.orEmpty() else intentCustomSoundFile
                val rawVolume = if (settings != null) settings.soundVolume else intentSoundVolume
                val soundVolume = if (rawVolume.isFinite()) rawVolume.coerceIn(0.0, 1.0) else 0.8

                val isTest = fireKey.startsWith("test::")
                if (!isTest) {
                    DidaNativeBridge.markReminderFired(
                        context = appCtx,
                        fireKey = fireKey,
                        taskId = taskId,
                        occKey = occKey,
                        reminderId = reminderId,
                        firedAtMs = System.currentTimeMillis(),
                    )
                }

                val isOngoing = rawMode == "ongoing" && !rawEscalated
                val effectiveStrong = !isOngoing && (rawMode == "strong" || rawEscalated) && policy != "soft_only"
                val effectiveMode = when {
                    effectiveStrong -> "strong"
                    isOngoing -> "ongoing"
                    else -> "soft"
                }
                val effectiveEscalated = effectiveStrong && rawEscalated
                val isSoftOnly = policy == "soft_only"
                val displayTitle = renderedTitle.ifBlank { title }
                val quickSnoozeMin = snoozePresets.firstOrNull()?.takeIf { it > 0 } ?: 10

                val alarmIntent = Intent(appCtx, StrongAlarmActivity::class.java).apply {
                    flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                        Intent.FLAG_ACTIVITY_CLEAR_TOP or
                        Intent.FLAG_ACTIVITY_SINGLE_TOP
                    putExtra(AlarmScheduler.EXTRA_FIRE_KEY, fireKey)
                    putExtra(AlarmScheduler.EXTRA_TASK_ID, taskId)
                    putExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY, occKey)
                    putExtra(AlarmScheduler.EXTRA_REMINDER_ID, reminderId)
                    putExtra(AlarmScheduler.EXTRA_TITLE, title)
                    putExtra(AlarmScheduler.EXTRA_RENDERED_TITLE, renderedTitle)
                    putExtra(AlarmScheduler.EXTRA_RENDERED_BODY, renderedBody)
                    putExtra(AlarmScheduler.EXTRA_MODE, effectiveMode)
                    putExtra(AlarmScheduler.EXTRA_SNOOZE_COUNT, snoozeCount)
                    putExtra(AlarmScheduler.EXTRA_ESCALATED_STRONG, effectiveEscalated)
                    putExtra(AlarmScheduler.EXTRA_SOFT_ONLY, isSoftOnly)
                    putExtra(AlarmScheduler.EXTRA_SNOOZE_PRESETS, snoozePresets.toIntArray())
                    putExtra(AlarmScheduler.EXTRA_AUTO_ESCALATE, autoEscalate)
                    putExtra(AlarmScheduler.EXTRA_DEFAULT_FOCUS_MIN, defaultFocusMinutes)
                    putExtra(AlarmScheduler.EXTRA_DEFAULT_ICEBREAKER_MIN, defaultIcebreakerMinutes)
                    putExtra(AlarmScheduler.EXTRA_STRONG_SOUND_PRESET, strongSoundPreset)
                    putExtra(AlarmScheduler.EXTRA_CUSTOM_SOUND_FILE, customSoundFile)
                    putExtra(AlarmScheduler.EXTRA_SOUND_VOLUME, soundVolume)
                }

                val reqBase = AlarmScheduler.requestCodeFor(fireKey)
                val notifId = AlarmScheduler.notificationIdFor(fireKey)
                val fullScreenPending = PendingIntent.getActivity(
                    appCtx,
                    reqBase,
                    alarmIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )

                // Direct Activity PendingIntent avoids Android 12–15 notification trampoline blocking.
                val startFocusIntent = Intent(appCtx, MainActivity::class.java).apply {
                    flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                        Intent.FLAG_ACTIVITY_CLEAR_TOP or
                        Intent.FLAG_ACTIVITY_SINGLE_TOP
                    putExtra(MainActivity.EXTRA_OPEN_VIEW, "pomodoro")
                    putExtra(MainActivity.EXTRA_START_FOCUS_FROM_REMINDER, true)
                    putExtra(MainActivity.EXTRA_NOTIFICATION_ID, notifId)
                    putExtra(AlarmScheduler.EXTRA_FIRE_KEY, fireKey)
                    putExtra(AlarmScheduler.EXTRA_TASK_ID, taskId)
                    putExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY, occKey)
                    putExtra(AlarmScheduler.EXTRA_REMINDER_ID, reminderId)
                    putExtra(AlarmScheduler.EXTRA_TITLE, title)
                }
                val focusAction = PendingIntent.getActivity(
                    appCtx,
                    (reqBase xor 31) and 0x7fffffff,
                    startFocusIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                val snoozeAction = buildActionPendingIntent(
                    context = appCtx,
                    action = NotificationActionReceiver.ACTION_SNOOZE,
                    requestOffset = 2,
                    fireKey = fireKey,
                    taskId = taskId,
                    occKey = occKey,
                    reminderId = reminderId,
                    title = title,
                    minutes = quickSnoozeMin.toLong(),
                )
                val completeAction = buildActionPendingIntent(
                    context = appCtx,
                    action = NotificationActionReceiver.ACTION_COMPLETE,
                    requestOffset = 3,
                    fireKey = fireKey,
                    taskId = taskId,
                    occKey = occKey,
                    reminderId = reminderId,
                    title = title,
                )
                val dismissAction = buildActionPendingIntent(
                    context = appCtx,
                    action = NotificationActionReceiver.ACTION_DISMISS,
                    requestOffset = 4,
                    fireKey = fireKey,
                    taskId = taskId,
                    occKey = occKey,
                    reminderId = reminderId,
                    title = title,
                )

                // Always post the CHANNEL_STRONG notification with sound enabled: Android 10–15 / HyperOS 4
                // may silently drop background startActivity() without throwing. StrongAlarmActivity cancels
                // the notification as soon as it actually renders so it becomes the sole audio source.
                if (canPostNotifications(appCtx)) {
                    val nm = appCtx.getSystemService(NotificationManager::class.java)
                    val notification = if (effectiveStrong) {
                        val contentText = renderedBody.ifBlank {
                            if (effectiveEscalated) {
                                "二次强提醒 · 点击开始专注或推迟"
                            } else {
                                "强提醒 · 锁屏闹钟已触发"
                            }
                        }
                        NotificationCompat.Builder(appCtx, AlarmScheduler.CHANNEL_STRONG)
                            .setSmallIcon(R.mipmap.ic_launcher)
                            .setContentTitle(displayTitle)
                            .setContentText(contentText)
                            .setCategory(NotificationCompat.CATEGORY_ALARM)
                            .setPriority(NotificationCompat.PRIORITY_MAX)
                            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
                            .setOngoing(true)
                            .setSilent(strongSoundPreset == "silent")
                            .setAutoCancel(false)
                            .setContentIntent(fullScreenPending)
                            .setFullScreenIntent(fullScreenPending, true)
                            .addAction(0, "开始专注", focusAction)
                            .addAction(0, "推迟${quickSnoozeMin}分", snoozeAction)
                            .addAction(0, "完成", completeAction)
                            .build()
                    } else if (isOngoing) {
                        val ongoingContent = renderedBody.ifBlank { "持续提醒 · 点击开始专注或完成" }
                        NotificationCompat.Builder(appCtx, AlarmScheduler.CHANNEL_SYNC_ONGOING)
                            .setSmallIcon(R.mipmap.ic_launcher)
                            .setContentTitle(displayTitle)
                            .setContentText(ongoingContent)
                            .setCategory(NotificationCompat.CATEGORY_REMINDER)
                            .setPriority(NotificationCompat.PRIORITY_LOW)
                            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
                            .setOngoing(true)
                            .setSilent(true)
                            .setAutoCancel(false)
                            .setContentIntent(fullScreenPending)
                            .addAction(0, "开始专注", focusAction)
                            .addAction(0, "完成", completeAction)
                            .addAction(0, "关闭", dismissAction)
                            .build()
                    } else {
                        val softContent = renderedBody.ifBlank {
                            if (isSoftOnly || !autoEscalate) {
                                "轻提醒 · 点击开始专注或稍后提醒"
                            } else {
                                "轻提醒 · 推迟后下次将升级为强提醒"
                            }
                        }
                        val snoozeLabel = if (isSoftOnly || !autoEscalate) {
                            "稍后 $quickSnoozeMin 分"
                        } else {
                            "稍后 $quickSnoozeMin 分（下次强提醒）"
                        }
                        NotificationCompat.Builder(appCtx, AlarmScheduler.CHANNEL_SOFT)
                            .setSmallIcon(R.mipmap.ic_launcher)
                            .setContentTitle(displayTitle)
                            .setContentText(softContent)
                            .setCategory(NotificationCompat.CATEGORY_REMINDER)
                            .setPriority(NotificationCompat.PRIORITY_HIGH)
                            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
                            .setAutoCancel(true)
                            .setContentIntent(fullScreenPending)
                            .addAction(0, "开始专注", focusAction)
                            .addAction(0, snoozeLabel, snoozeAction)
                            .addAction(0, "完成", completeAction)
                            .build()
                    }
                    nm?.notify(notifId, notification)
                }

                if (effectiveStrong) {
                    try {
                        appCtx.startActivity(alarmIntent)
                    } catch (err: Throwable) {
                        Log.d(TAG, "Direct startActivity blocked; relying on fullScreenIntent", err)
                    }
                }

                if (!isTest) {
                    AlarmScheduler.rescheduleAll(appCtx)
                    WidgetRefresh.refreshAll(appCtx)
                }
            } finally {
                pendingResult.finish()
            }
        }
    }

    private fun canPostNotifications(context: Context): Boolean {
        val nm = context.getSystemService(NotificationManager::class.java) ?: return false
        if (!nm.areNotificationsEnabled()) return false
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
        } else {
            true
        }
    }

    private fun buildActionPendingIntent(
        context: Context,
        action: String,
        requestOffset: Int,
        fireKey: String,
        taskId: String,
        occKey: String,
        reminderId: String,
        title: String,
        minutes: Long = 10L,
    ): PendingIntent {
        val intent = Intent(context, NotificationActionReceiver::class.java).apply {
            this.action = action
            putExtra(AlarmScheduler.EXTRA_FIRE_KEY, fireKey)
            putExtra(AlarmScheduler.EXTRA_TASK_ID, taskId)
            putExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY, occKey)
            putExtra(AlarmScheduler.EXTRA_REMINDER_ID, reminderId)
            putExtra(AlarmScheduler.EXTRA_TITLE, title)
            putExtra(NotificationActionReceiver.EXTRA_MINUTES, minutes)
        }
        val reqCode = (AlarmScheduler.requestCodeFor(fireKey) xor (requestOffset * 31)) and 0x7fffffff
        return PendingIntent.getBroadcast(
            context,
            reqCode,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    companion object {
        const val ACTION_FIRE_REMINDER = "com.didalike.app.ACTION_FIRE_REMINDER"
        private const val TAG = "AlarmReceiver"
    }
}
