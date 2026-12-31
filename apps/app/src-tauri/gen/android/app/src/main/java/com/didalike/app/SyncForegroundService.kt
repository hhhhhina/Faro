package com.didalike.app

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit

class SyncForegroundService : Service() {
    private var scheduler: ScheduledExecutorService? = null
    private var connectivityManager: ConnectivityManager? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    @Volatile
    private var destroyed = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        AlarmScheduler.ensureChannels(this)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Android 8+ requires startForeground() immediately even if we exit early;
        // Android 12–15 can throw ForegroundServiceStartNotAllowedException/SecurityException.
        try {
            startForegroundCompat(buildOngoingNotification("Wi-Fi 同步连接中..."))
        } catch (err: Throwable) {
            Log.w(TAG, "Unable to enter foreground for SyncForegroundService", err)
            stopSelf()
            return START_NOT_STICKY
        }

        if (!isWifiConnected(this)) {
            stopSelf()
            return START_NOT_STICKY
        }

        registerWifiCallback()
        startPeriodicSync()
        return START_NOT_STICKY
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        Log.w(TAG, "Android 15 dataSync FGS timeout reached (fgsType=$fgsType); stopping cleanly")
        stopSelf()
    }

    override fun onDestroy() {
        destroyed = true
        unregisterWifiCallback()
        scheduler?.shutdownNow()
        scheduler = null
        super.onDestroy()
    }

    private fun startForegroundCompat(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                ONGOING_NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
            )
        } else {
            startForeground(ONGOING_NOTIFICATION_ID, notification)
        }
    }

    private fun registerWifiCallback() {
        if (networkCallback != null) return
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        connectivityManager = cm
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onLost(network: Network) {
                if (!isWifiConnected(this@SyncForegroundService)) {
                    stopSelf()
                }
            }
        }
        try {
            val request = NetworkRequest.Builder()
                .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .build()
            cm.registerNetworkCallback(request, callback)
            networkCallback = callback
        } catch (err: Throwable) {
            Log.w(TAG, "Failed to register Wi-Fi callback", err)
        }
    }

    private fun unregisterWifiCallback() {
        val cm = connectivityManager
        val cb = networkCallback
        if (cm != null && cb != null) {
            try {
                cm.unregisterNetworkCallback(cb)
            } catch (_: Throwable) {
            }
        }
        networkCallback = null
    }

    private fun startPeriodicSync() {
        if (scheduler != null) return
        val exec = Executors.newSingleThreadScheduledExecutor { runnable ->
            Thread(runnable, "dida-wifi-sync").apply { isDaemon = true }
        }
        scheduler = exec
        exec.scheduleWithFixedDelay(
            { runSyncTick() },
            0L,
            SYNC_INTERVAL_SEC,
            TimeUnit.SECONDS,
        )
    }

    private fun runSyncTick() {
        if (destroyed) return
        if (!isWifiConnected(this)) {
            stopSelf()
            return
        }
        val status = DidaNativeBridge.getLanClientStatus(this)
        if (!status.paired) {
            stopSelf()
            return
        }

        val summary = DidaNativeBridge.lanSyncOnce(this)
        val today = DidaNativeBridge.widgetTodaySnapshot(this)
        val pendingCount = (today?.overdueCount ?: 0) + (today?.todayCount ?: 0)

        val message = when {
            summary == null -> "今日待办 $pendingCount 项 · Wi-Fi 等待主机响应"
            !summary.paired -> {
                stopSelf()
                return
            }
            summary.appliedOps > 0 -> {
                AlarmScheduler.rescheduleAll(this)
                CalendarSyncManager.syncNow(this)
                WidgetRefresh.refreshAll(this)
                "今日待办 $pendingCount 项 · 已同步 ${summary.appliedOps} 条更新"
            }
            else -> "今日待办 $pendingCount 项 · Wi-Fi 同步在线"
        }

        val nm = getSystemService(NotificationManager::class.java)
        nm?.notify(ONGOING_NOTIFICATION_ID, buildOngoingNotification(message))
    }

    private fun buildOngoingNotification(text: String): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            ONGOING_NOTIFICATION_ID,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_CLEAR_TOP or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP
                putExtra(MainActivity.EXTRA_OPEN_VIEW, "today")
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, AlarmScheduler.CHANNEL_SYNC_ONGOING)
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle("Faro · 澄屿")
            .setContentText(text)
            .setOngoing(true)
            .setSilent(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setContentIntent(openIntent)
            .build()
    }

    companion object {
        private const val TAG = "SyncForegroundService"
        private const val SYNC_INTERVAL_SEC = 45L
        const val ONGOING_NOTIFICATION_ID = 9001

        fun isWifiConnected(context: Context): Boolean {
            val cm = context.getSystemService(ConnectivityManager::class.java) ?: return false
            val active = cm.activeNetwork ?: return false
            val caps = cm.getNetworkCapabilities(active) ?: return false
            return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
        }

        /** Call from background thread so JNI pairing lookup never blocks the UI thread. */
        fun syncServiceStateForCurrentNetwork(context: Context) {
            val appCtx = context.applicationContext
            val serviceIntent = Intent(appCtx, SyncForegroundService::class.java)
            if (!isWifiConnected(appCtx)) {
                try {
                    appCtx.stopService(serviceIntent)
                } catch (_: Throwable) {
                }
                return
            }

            val paired = DidaNativeBridge.getLanClientStatus(appCtx).paired
            if (paired) {
                try {
                    ContextCompat.startForegroundService(appCtx, serviceIntent)
                } catch (err: Throwable) {
                    Log.w(TAG, "Unable to start SyncForegroundService", err)
                }
            } else {
                try {
                    appCtx.stopService(serviceIntent)
                } catch (_: Throwable) {
                }
            }
        }
    }
}
