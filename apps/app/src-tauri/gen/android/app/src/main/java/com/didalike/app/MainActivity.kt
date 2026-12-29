package com.didalike.app

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat

class MainActivity : TauriActivity() {
    @Volatile
    internal var pendingOpenView: String? = null

    private var webViewRef: WebView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        captureOpenView(intent)
        super.onCreate(savedInstanceState)
        requestNotificationPermissionOnce()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val view = captureOpenView(intent)
        if (view != null) {
            dispatchOpenViewToWebView(view)
        }
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        webViewRef = webView
        webView.addJavascriptInterface(AndroidHyperOsJsBridge(this), "DidaAndroidBridge")
        // Keep pendingOpenView queued so App.tsx consumes it cleanly on mount without race conditions.
    }

    override fun onResume() {
        super.onResume()
        val appCtx = applicationContext
        DidaExecutors.io.execute {
            AlarmScheduler.ensureChannels(appCtx)
            AlarmScheduler.rescheduleAll(appCtx)
            WidgetRefresh.refreshAll(appCtx)
            SyncForegroundService.syncServiceStateForCurrentNetwork(appCtx)
        }
    }

    internal fun consumePendingOpenView(): String {
        val current = pendingOpenView.orEmpty()
        pendingOpenView = null
        return current
    }

    private fun captureOpenView(source: Intent?): String? {
        val raw = source?.getStringExtra(EXTRA_OPEN_VIEW)?.trim()
        if (raw.isNullOrEmpty() || raw !in ALLOWED_OPEN_VIEWS) return null
        pendingOpenView = raw
        return raw
    }

    private fun dispatchOpenViewToWebView(view: String) {
        if (view !in ALLOWED_OPEN_VIEWS) return
        val wv = webViewRef ?: return
        wv.post {
            wv.evaluateJavascript(
                "window.dispatchEvent(new CustomEvent('dida:open-view', { detail: { view: '$view' } }));",
                null,
            )
        }
    }

    private fun requestNotificationPermissionOnce() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val granted = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.POST_NOTIFICATIONS,
        ) == PackageManager.PERMISSION_GRANTED
        if (granted) return

        val prefs = getSharedPreferences(PREFS_APP, Context.MODE_PRIVATE)
        if (prefs.getBoolean(KEY_ASKED_NOTIF_PERMISSION, false)) return
        prefs.edit().putBoolean(KEY_ASKED_NOTIF_PERMISSION, true).apply()

        ActivityCompat.requestPermissions(
            this,
            arrayOf(Manifest.permission.POST_NOTIFICATIONS),
            REQ_POST_NOTIFICATIONS,
        )
    }

    companion object {
        const val EXTRA_OPEN_VIEW = "open_view"
        private const val PREFS_APP = "dida_app_prefs"
        private const val KEY_ASKED_NOTIF_PERMISSION = "asked_post_notifications"
        private const val REQ_POST_NOTIFICATIONS = 1001
        private val ALLOWED_OPEN_VIEWS = setOf("pomodoro", "calendar", "habits", "quick_add", "today")
    }
}

class AndroidHyperOsJsBridge(private val activity: MainActivity) {
    @JavascriptInterface
    fun getPermissionStatus(): String {
        return HyperOsHelper.getPermissionStatusJson(activity.applicationContext)
    }

    @JavascriptInterface
    fun openHyperOsSetting(kind: String): Boolean {
        return HyperOsHelper.openSetting(activity.applicationContext, kind)
    }

    @JavascriptInterface
    fun rescheduleAlarms(): Boolean {
        val appCtx = activity.applicationContext
        DidaExecutors.io.execute {
            AlarmScheduler.ensureChannels(appCtx)
            AlarmScheduler.rescheduleAll(appCtx)
            WidgetRefresh.refreshAll(appCtx)
            SyncForegroundService.syncServiceStateForCurrentNetwork(appCtx)
        }
        return true
    }

    @JavascriptInterface
    fun triggerTestAlarm(mode: String): Boolean {
        val normalized = if (mode == "strong") "strong" else "soft"
        val appCtx = activity.applicationContext
        val intent = Intent(appCtx, StrongAlarmActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_CLEAR_TOP or
                Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(AlarmScheduler.EXTRA_FIRE_KEY, "test::android::${System.currentTimeMillis()}")
            putExtra(AlarmScheduler.EXTRA_TASK_ID, "")
            putExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY, "")
            putExtra(AlarmScheduler.EXTRA_REMINDER_ID, "")
            putExtra(
                AlarmScheduler.EXTRA_TITLE,
                if (normalized == "strong") "强提醒测试" else "轻提醒测试",
            )
            putExtra(AlarmScheduler.EXTRA_MODE, normalized)
            putExtra(AlarmScheduler.EXTRA_ESCALATED_STRONG, false)
        }
        return try {
            appCtx.startActivity(intent)
            true
        } catch (_: Throwable) {
            false
        }
    }

    @JavascriptInterface
    fun consumePendingView(): String {
        return activity.consumePendingOpenView()
    }
}
