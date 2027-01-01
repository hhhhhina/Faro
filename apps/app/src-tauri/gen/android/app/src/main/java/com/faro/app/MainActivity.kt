package com.faro.app

import android.Manifest
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
    private val deepLinkLock = Any()
    private var pendingOpenView: String? = null
    private var webViewRef: WebView? = null
    private var lastResumeDispatchMs: Long = 0L
    private var backCallbackRegistered: Boolean = false

    @Volatile
    private var webViewReady: Boolean = false

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        val launchedFromHistory =
            ((intent?.flags ?: 0) and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0
        if (savedInstanceState == null && !launchedFromHistory) {
            handleIncomingIntent(intent, fromNewIntent = false)
        }
        super.onCreate(savedInstanceState)
        applyEdgeToEdgeInsets()
        requestNotificationPermissionOnce()
    }

    private fun applyEdgeToEdgeInsets() {
        val contentView: View = findViewById(android.R.id.content) ?: return
        ViewCompat.setOnApplyWindowInsetsListener(contentView) { view, insets ->
            val sys = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or
                    WindowInsetsCompat.Type.displayCutout() or
                    WindowInsetsCompat.Type.ime(),
            )
            view.setPadding(sys.left, sys.top, sys.right, sys.bottom)
            WindowInsetsCompat.CONSUMED
        }
        ViewCompat.requestApplyInsets(contentView)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingIntent(intent, fromNewIntent = true)
    }

    override fun onDestroy() {
        synchronized(deepLinkLock) {
            webViewRef = null
            webViewReady = false
        }
        super.onDestroy()
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        synchronized(deepLinkLock) {
            webViewRef = webView
            webViewReady = false
        }
        webView.addJavascriptInterface(AndroidHyperOsJsBridge(this), "FaroAndroidBridge")
        if (!backCallbackRegistered) {
            backCallbackRegistered = true
            onBackPressedDispatcher.addCallback(
                this,
                object : OnBackPressedCallback(true) {
                    override fun handleOnBackPressed() {
                        val wv = synchronized(deepLinkLock) {
                            if (webViewReady) webViewRef else null
                        }
                        if (wv == null) {
                            moveTaskToBack(true)
                            return
                        }
                        wv.evaluateJavascript("window.__faroBack ? !!window.__faroBack() : false") { result ->
                            if (result != "true") {
                                runOnUiThread {
                                    if (!isFinishing && !isDestroyed) {
                                        moveTaskToBack(true)
                                    }
                                }
                            }
                        }
                    }
                },
            )
        }
        // Keep pendingOpenView queued until App.tsx mounts and calls consumePendingView().
    }

    override fun onResume() {
        super.onResume()
        val appCtx = applicationContext
        FaroExecutors.io.execute {
            AlarmScheduler.ensureChannels(appCtx)
            AlarmScheduler.rescheduleAll(appCtx)
            CalendarSyncManager.syncNow(appCtx)
            WidgetRefresh.refreshAll(appCtx)
            SyncForegroundService.syncServiceStateForCurrentNetwork(appCtx)
        }

        val targetWebView = synchronized(deepLinkLock) {
            val now = System.currentTimeMillis()
            if (webViewReady && webViewRef != null && now - lastResumeDispatchMs >= RESUME_THROTTLE_MS) {
                lastResumeDispatchMs = now
                webViewRef
            } else {
                null
            }
        }
        targetWebView?.post {
            targetWebView.evaluateJavascript(
                "window.dispatchEvent(new CustomEvent('faro:android-resume'));",
                null,
            )
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_CALENDAR_PERMISSIONS) {
            val appCtx = applicationContext
            if (CalendarSyncManager.hasCalendarPermissions(appCtx)) {
                FaroExecutors.io.execute {
                    CalendarSyncManager.syncNow(appCtx)
                }
            }
            val targetWebView = synchronized(deepLinkLock) {
                if (webViewReady) webViewRef else null
            }
            targetWebView?.post {
                targetWebView.evaluateJavascript(
                    "window.dispatchEvent(new CustomEvent('faro:android-resume'));",
                    null,
                )
            }
        }
    }

    internal fun consumePendingOpenView(): String {
        return synchronized(deepLinkLock) {
            webViewReady = true
            val current = pendingOpenView.orEmpty()
            pendingOpenView = null
            current
        }
    }

    private fun captureOpenView(source: Intent?): String? {
        val raw = source?.getStringExtra(EXTRA_OPEN_VIEW)?.trim()
        if (raw.isNullOrEmpty() || raw !in ALLOWED_OPEN_VIEWS) return null
        return raw
    }

    private fun handleIncomingIntent(source: Intent?, fromNewIntent: Boolean) {
        if (source?.getBooleanExtra(EXTRA_START_FOCUS_FROM_REMINDER, false) == true) {
            // Clear one-shot extra so activity recreation does not replay focus creation.
            source.removeExtra(EXTRA_START_FOCUS_FROM_REMINDER)
            val fireKey = source.getStringExtra(AlarmScheduler.EXTRA_FIRE_KEY).orEmpty()
            val taskId = source.getStringExtra(AlarmScheduler.EXTRA_TASK_ID).orEmpty()
            val occKey = source.getStringExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY).orEmpty()
            val reminderId = source.getStringExtra(AlarmScheduler.EXTRA_REMINDER_ID).orEmpty()
            val title = source.getStringExtra(AlarmScheduler.EXTRA_TITLE).orEmpty().ifBlank { "专注任务" }
            val notifId = source.getIntExtra(EXTRA_NOTIFICATION_ID, -1)
            val isTest = fireKey.startsWith("test::")

            StrongAlarmActivity.dismissIfRunning()
            val appCtx = applicationContext

            FaroExecutors.io.execute {
                val nm = appCtx.getSystemService(NotificationManager::class.java)
                if (notifId > 0) {
                    nm?.cancel(notifId)
                } else if (fireKey.isNotEmpty()) {
                    nm?.cancel(AlarmScheduler.notificationIdFor(fireKey))
                }
                if (fireKey.isNotEmpty()) {
                    FaroNativeBridge.startFocusFromReminder(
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
                // Synchronized handoff: dispatch only once App.tsx has called consumePendingView();
                // otherwise queue pendingOpenView so cold launch never drops "pomodoro".
                enqueueOrDispatchOpenView("pomodoro")
            }
            return
        }

        val view = captureOpenView(source)
        if (view != null) {
            if (fromNewIntent) {
                enqueueOrDispatchOpenView(view)
            } else {
                synchronized(deepLinkLock) {
                    pendingOpenView = view
                }
            }
        }
    }

    private fun enqueueOrDispatchOpenView(view: String) {
        if (view !in ALLOWED_OPEN_VIEWS) return
        val targetWebView = synchronized(deepLinkLock) {
            if (webViewReady && webViewRef != null) {
                pendingOpenView = null
                webViewRef
            } else {
                pendingOpenView = view
                null
            }
        }
        targetWebView?.post {
            targetWebView.evaluateJavascript(
                "window.dispatchEvent(new CustomEvent('faro:open-view', { detail: { view: '$view' } }));",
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
        const val EXTRA_START_FOCUS_FROM_REMINDER = "start_focus_from_reminder"
        const val EXTRA_NOTIFICATION_ID = "notification_id"
        private const val PREFS_APP = "faro_app_prefs"
        private const val KEY_ASKED_NOTIF_PERMISSION = "asked_post_notifications"
        private const val REQ_POST_NOTIFICATIONS = 1001
        internal const val REQ_CALENDAR_PERMISSIONS = 1002
        private const val RESUME_THROTTLE_MS = 400L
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
        FaroExecutors.io.execute {
            AlarmScheduler.ensureChannels(appCtx)
            AlarmScheduler.rescheduleAll(appCtx)
            CalendarSyncManager.syncNow(appCtx)
            WidgetRefresh.refreshAll(appCtx)
            SyncForegroundService.syncServiceStateForCurrentNetwork(appCtx)
        }
        return true
    }

    @JavascriptInterface
    fun requestCalendarPermissions(): Boolean {
        if (CalendarSyncManager.hasCalendarPermissions(activity.applicationContext)) {
            return true
        }
        activity.runOnUiThread {
            ActivityCompat.requestPermissions(
                activity,
                arrayOf(
                    Manifest.permission.READ_CALENDAR,
                    Manifest.permission.WRITE_CALENDAR,
                ),
                MainActivity.REQ_CALENDAR_PERMISSIONS,
            )
        }
        return false
    }

    @JavascriptInterface
    fun listWritableCalendars(): String {
        return CalendarSyncManager.listWritableCalendarsJson(activity.applicationContext)
    }

    @JavascriptInterface
    fun triggerCalendarSync(): Boolean {
        val appCtx = activity.applicationContext
        FaroExecutors.io.execute {
            CalendarSyncManager.syncNow(appCtx)
        }
        return true
    }

    @JavascriptInterface
    fun triggerTestAlarm(mode: String): Boolean {
        val appCtx = activity.applicationContext
        val upcoming = FaroNativeBridge.listUpcomingReminders(appCtx, horizonMs = 0L)
        val settings = if (upcoming == null) FaroNativeBridge.getDeviceReminderSettings(appCtx) else null
        val policy = upcoming?.policy ?: settings?.policy ?: FaroNativeBridge.getDeviceReminderPolicy(appCtx)
        if (policy == "silent") {
            return false
        }
        val requestedStrong = mode == "strong"
        val normalized = if (requestedStrong && policy != "soft_only") "strong" else "soft"
        val snoozePresets = upcoming?.snoozePresets ?: listOf(10, 20, 30, 60)
        val autoEscalate = upcoming?.autoEscalateOnSnooze ?: true
        val defaultFocusMinutes = upcoming?.defaultFocusMinutes ?: 25
        val defaultIcebreakerMinutes = upcoming?.defaultIcebreakerMinutes ?: 5
        val strongSoundPreset = upcoming?.strongSoundPreset ?: settings?.strongSoundPreset ?: "alarm_pulse"
        val customSoundFile = upcoming?.customSoundFile ?: settings?.customSoundFile
        val soundVolume = upcoming?.soundVolume ?: settings?.soundVolume ?: 0.8
        val title = if (normalized == "strong") "强提醒测试" else "轻提醒测试"
        val renderedTitle = if (normalized == "strong") "Faro 强提醒测试" else "Faro 轻提醒测试"
        val renderedBody = "这是一个测试提醒，不会写入你的任务或日历"
        val intent = Intent(appCtx, StrongAlarmActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_CLEAR_TOP or
                Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(AlarmScheduler.EXTRA_FIRE_KEY, "test::android::${System.currentTimeMillis()}")
            putExtra(AlarmScheduler.EXTRA_TASK_ID, "")
            putExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY, "")
            putExtra(AlarmScheduler.EXTRA_REMINDER_ID, "")
            putExtra(AlarmScheduler.EXTRA_TITLE, title)
            putExtra(AlarmScheduler.EXTRA_RENDERED_TITLE, renderedTitle)
            putExtra(AlarmScheduler.EXTRA_RENDERED_BODY, renderedBody)
            putExtra(AlarmScheduler.EXTRA_MODE, normalized)
            putExtra(AlarmScheduler.EXTRA_ESCALATED_STRONG, false)
            putExtra(AlarmScheduler.EXTRA_SOFT_ONLY, policy == "soft_only")
            putExtra(AlarmScheduler.EXTRA_SNOOZE_PRESETS, snoozePresets.toIntArray())
            putExtra(AlarmScheduler.EXTRA_AUTO_ESCALATE, autoEscalate)
            putExtra(AlarmScheduler.EXTRA_DEFAULT_FOCUS_MIN, defaultFocusMinutes)
            putExtra(AlarmScheduler.EXTRA_DEFAULT_ICEBREAKER_MIN, defaultIcebreakerMinutes)
            putExtra(AlarmScheduler.EXTRA_STRONG_SOUND_PRESET, strongSoundPreset)
            putExtra(AlarmScheduler.EXTRA_CUSTOM_SOUND_FILE, customSoundFile.orEmpty())
            putExtra(AlarmScheduler.EXTRA_SOUND_VOLUME, soundVolume)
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
