package com.didalike.app

import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class NotificationActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.action ?: return
        val appCtx = context.applicationContext
        val pendingResult = goAsync()

        val fireKey = intent.getStringExtra(AlarmScheduler.EXTRA_FIRE_KEY).orEmpty()
        val taskId = intent.getStringExtra(AlarmScheduler.EXTRA_TASK_ID).orEmpty()
        val occKey = intent.getStringExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY).orEmpty()
        val reminderId = intent.getStringExtra(AlarmScheduler.EXTRA_REMINDER_ID).orEmpty()
        val title = intent.getStringExtra(AlarmScheduler.EXTRA_TITLE).orEmpty().ifBlank { "专注任务" }
        val minutes = intent.getLongExtra(EXTRA_MINUTES, 10L)

        DidaExecutors.io.execute {
            try {
                if (fireKey.isNotEmpty()) {
                    val nm = appCtx.getSystemService(NotificationManager::class.java)
                    nm?.cancel(AlarmScheduler.notificationIdFor(fireKey))
                }
                val isTest = fireKey.startsWith("test::")

                when (action) {
                    ACTION_START_FOCUS -> {
                        if (fireKey.isNotEmpty()) {
                            DidaNativeBridge.startFocusFromReminder(
                                context = appCtx,
                                fireKey = fireKey,
                                taskId = taskId,
                                occKey = occKey,
                                reminderId = reminderId,
                                title = title,
                            )
                        }
                        if (!isTest) {
                            AlarmScheduler.rescheduleAll(appCtx)
                            WidgetRefresh.refreshAll(appCtx)
                        }
                        val launch = Intent(appCtx, MainActivity::class.java).apply {
                            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                                Intent.FLAG_ACTIVITY_CLEAR_TOP or
                                Intent.FLAG_ACTIVITY_SINGLE_TOP
                            putExtra(MainActivity.EXTRA_OPEN_VIEW, "pomodoro")
                        }
                        appCtx.startActivity(launch)
                    }

                    ACTION_COMPLETE -> {
                        if (!isTest && taskId.isNotEmpty()) {
                            DidaNativeBridge.completeTaskOrOccurrence(appCtx, taskId, occKey)
                        }
                        if (!isTest && fireKey.isNotEmpty()) {
                            DidaNativeBridge.dismissReminder(
                                context = appCtx,
                                fireKey = fireKey,
                                taskId = taskId,
                                occKey = occKey,
                                reminderId = reminderId,
                            )
                        }
                        if (!isTest) {
                            AlarmScheduler.rescheduleAll(appCtx)
                            WidgetRefresh.refreshAll(appCtx)
                        }
                    }

                    ACTION_SNOOZE -> {
                        if (!isTest && fireKey.isNotEmpty()) {
                            DidaNativeBridge.snoozeReminder(
                                context = appCtx,
                                fireKey = fireKey,
                                taskId = taskId,
                                occKey = occKey,
                                reminderId = reminderId,
                                minutes = minutes,
                            )
                            AlarmScheduler.rescheduleAll(appCtx)
                        }
                    }

                    ACTION_DISMISS -> {
                        if (!isTest && fireKey.isNotEmpty()) {
                            DidaNativeBridge.dismissReminder(
                                context = appCtx,
                                fireKey = fireKey,
                                taskId = taskId,
                                occKey = occKey,
                                reminderId = reminderId,
                            )
                            AlarmScheduler.rescheduleAll(appCtx)
                        }
                    }
                }
            } finally {
                pendingResult.finish()
            }
        }
    }

    companion object {
        const val ACTION_START_FOCUS = "com.didalike.app.ACTION_START_FOCUS"
        const val ACTION_COMPLETE = "com.didalike.app.ACTION_COMPLETE"
        const val ACTION_SNOOZE = "com.didalike.app.ACTION_SNOOZE"
        const val ACTION_DISMISS = "com.didalike.app.ACTION_DISMISS"
        const val EXTRA_MINUTES = "minutes"
    }
}
