package com.didalike.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build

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
                CalendarSyncManager.syncNow(appCtx)
                WidgetRefresh.refreshAll(appCtx)
                // Android 15 (API 35+) forbids launching dataSync FGS from BOOT_COMPLETED / MY_PACKAGE_REPLACED.
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) {
                    SyncForegroundService.syncServiceStateForCurrentNetwork(appCtx)
                }
            } finally {
                pendingResult.finish()
            }
        }
    }
}
