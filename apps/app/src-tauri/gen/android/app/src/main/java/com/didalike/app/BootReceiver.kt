package com.didalike.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.action ?: return
        if (
            action != Intent.ACTION_BOOT_COMPLETED &&
            action != Intent.ACTION_TIME_CHANGED &&
            action != Intent.ACTION_TIMEZONE_CHANGED &&
            action != Intent.ACTION_MY_PACKAGE_REPLACED
        ) {
            return
        }
        val appCtx = context.applicationContext
        val pendingResult = goAsync()
        DidaExecutors.io.execute {
            try {
                AlarmScheduler.ensureChannels(appCtx)
                AlarmScheduler.rescheduleAll(appCtx)
                WidgetRefresh.refreshAll(appCtx)
                SyncForegroundService.syncServiceStateForCurrentNetwork(appCtx)
            } finally {
                pendingResult.finish()
            }
        }
    }
}
