package com.didalike.app

import android.app.KeyguardManager
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.Ringtone
import android.media.RingtoneManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.view.WindowManager
import android.widget.Button
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import java.lang.ref.WeakReference
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class StrongAlarmActivity : AppCompatActivity() {
    private var fireKey: String = ""
    private var taskId: String = ""
    private var occKey: String = ""
    private var reminderId: String = ""
    private var taskTitle: String = "任务提醒"
    private var mode: String = "strong"
    private var escalatedStrong: Boolean = false
    private var softOnlyPolicy: Boolean = false

    private var ringtone: Ringtone? = null
    private var vibrator: Vibrator? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private val autoSilenceRunnable = Runnable { stopAlertEffects() }
    private var actionTaken = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        synchronized(StrongAlarmActivity::class.java) {
            currentInstance = WeakReference(this)
        }
        configureLockScreenWindow()
        setContentView(R.layout.activity_strong_alarm)
        bindFromIntent(intent)
        setupButtons()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        stopAlertEffects()
        actionTaken = false
        setActionButtonsEnabled(true)
        bindFromIntent(intent)
    }

    override fun onDestroy() {
        stopAlertEffects()
        synchronized(StrongAlarmActivity::class.java) {
            if (currentInstance?.get() === this) {
                currentInstance = null
            }
        }
        super.onDestroy()
    }

    private fun configureLockScreenWindow() {
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
            val km = getSystemService(KeyguardManager::class.java)
            try {
                km?.requestDismissKeyguard(this, null)
            } catch (_: Throwable) {
                // Safe no-op if ROM refuses keyguard dismissal while showing above lockscreen.
            }
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(
                WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
                    WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON,
            )
        }
    }

    private fun bindFromIntent(sourceIntent: Intent?) {
        fireKey = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_FIRE_KEY).orEmpty()
        taskId = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_TASK_ID).orEmpty()
        occKey = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_OCCURRENCE_KEY).orEmpty()
        reminderId = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_REMINDER_ID).orEmpty()
        taskTitle = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_TITLE).orEmpty().ifBlank { "任务提醒" }
        mode = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_MODE).orEmpty().ifBlank { "strong" }
        escalatedStrong = sourceIntent?.getBooleanExtra(AlarmScheduler.EXTRA_ESCALATED_STRONG, false) ?: false
        softOnlyPolicy = sourceIntent?.getBooleanExtra(AlarmScheduler.EXTRA_SOFT_ONLY, false) ?: false

        val isStrong = mode == "strong" || escalatedStrong
        val badgeView = findViewById<TextView>(R.id.tv_alarm_badge)
        val timeView = findViewById<TextView>(R.id.tv_alarm_time)
        val titleView = findViewById<TextView>(R.id.tv_alarm_title)
        val hintView = findViewById<TextView>(R.id.tv_alarm_hint)

        badgeView.text = when {
            escalatedStrong -> "二次强提醒"
            isStrong -> "强提醒"
            else -> "任务提醒"
        }
        badgeView.setBackgroundResource(
            if (isStrong) R.drawable.bg_pill_accent else R.drawable.bg_pill_glass,
        )

        val timeFmt = SimpleDateFormat("HH:mm", Locale.getDefault())
        timeView.text = timeFmt.format(Date())
        titleView.text = taskTitle
        hintView.text = when {
            isStrong -> "开始专注将立即关闭本次提醒并进入番茄钟"
            softOnlyPolicy -> "点击开始专注进入番茄钟，或稍后再次提醒"
            else -> "稍后提醒将在下次自动升级为强提醒"
        }

        // Cancel the fallback notification as soon as the overlay is genuinely shown so
        // StrongAlarmActivity is the sole audio source without muting blocked BAL launches.
        if (fireKey.isNotEmpty()) {
            cancelNotification(applicationContext, fireKey)
        }
        startAlertEffects(isStrong)
    }

    private fun setActionButtonsEnabled(enabled: Boolean) {
        val ids = listOf(
            R.id.btn_start_focus,
            R.id.btn_complete_task,
            R.id.btn_dismiss_alarm,
            R.id.btn_snooze_10,
            R.id.btn_snooze_20,
            R.id.btn_snooze_30,
            R.id.btn_snooze_60,
        )
        for (id in ids) {
            findViewById<Button>(id)?.isEnabled = enabled
        }
    }

    private fun setupButtons() {
        findViewById<Button>(R.id.btn_start_focus).setOnClickListener {
            if (actionTaken) return@setOnClickListener
            actionTaken = true
            stopAlertEffects()
            setActionButtonsEnabled(false)
            val appCtx = applicationContext
            val fk = fireKey
            val tid = taskId
            val ok = occKey
            val rid = reminderId
            val title = taskTitle
            val isTest = fk.startsWith("test::")

            DidaExecutors.io.execute {
                if (fk.isNotEmpty()) {
                    DidaNativeBridge.startFocusFromReminder(appCtx, fk, tid, ok, rid, title)
                    cancelNotification(appCtx, fk)
                }
                if (!isTest) {
                    AlarmScheduler.rescheduleAll(appCtx)
                    WidgetRefresh.refreshAll(appCtx)
                }
                // Keep StrongAlarmActivity alive until startActivity runs so its foreground BAL token applies.
                runOnUiThread {
                    if (!isFinishing && !isDestroyed) {
                        val launch = Intent(this, MainActivity::class.java).apply {
                            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                                Intent.FLAG_ACTIVITY_CLEAR_TOP or
                                Intent.FLAG_ACTIVITY_SINGLE_TOP
                            putExtra(MainActivity.EXTRA_OPEN_VIEW, "pomodoro")
                        }
                        try {
                            startActivity(launch)
                        } catch (_: Throwable) {
                        }
                        finish()
                    }
                }
            }
        }

        findViewById<Button>(R.id.btn_complete_task).setOnClickListener {
            if (actionTaken) return@setOnClickListener
            actionTaken = true
            stopAlertEffects()
            val appCtx = applicationContext
            val fk = fireKey
            val tid = taskId
            val ok = occKey
            val rid = reminderId
            val isTest = fk.startsWith("test::")

            DidaExecutors.io.execute {
                if (!isTest && tid.isNotEmpty()) {
                    DidaNativeBridge.completeTaskOrOccurrence(appCtx, tid, ok)
                }
                if (!isTest && fk.isNotEmpty()) {
                    DidaNativeBridge.dismissReminder(appCtx, fk, tid, ok, rid)
                }
                if (fk.isNotEmpty()) {
                    cancelNotification(appCtx, fk)
                }
                if (!isTest) {
                    AlarmScheduler.rescheduleAll(appCtx)
                    WidgetRefresh.refreshAll(appCtx)
                }
            }
            Toast.makeText(this, if (isTest) "测试完成" else "任务已完成", Toast.LENGTH_SHORT).show()
            finish()
        }

        findViewById<Button>(R.id.btn_dismiss_alarm).setOnClickListener {
            if (actionTaken) return@setOnClickListener
            actionTaken = true
            stopAlertEffects()
            val appCtx = applicationContext
            val fk = fireKey
            val tid = taskId
            val ok = occKey
            val rid = reminderId
            val isTest = fk.startsWith("test::")

            DidaExecutors.io.execute {
                if (!isTest && fk.isNotEmpty()) {
                    DidaNativeBridge.dismissReminder(appCtx, fk, tid, ok, rid)
                }
                if (fk.isNotEmpty()) {
                    cancelNotification(appCtx, fk)
                }
                if (!isTest) {
                    AlarmScheduler.rescheduleAll(appCtx)
                }
            }
            finish()
        }

        val snoozeButtons = listOf(
            R.id.btn_snooze_10 to 10L,
            R.id.btn_snooze_20 to 20L,
            R.id.btn_snooze_30 to 30L,
            R.id.btn_snooze_60 to 60L,
        )
        for ((viewId, minutes) in snoozeButtons) {
            findViewById<Button>(viewId).setOnClickListener {
                handleSnooze(minutes)
            }
        }
    }

    private fun handleSnooze(minutes: Long) {
        if (actionTaken) return
        actionTaken = true
        stopAlertEffects()
        val appCtx = applicationContext
        val fk = fireKey
        val tid = taskId
        val ok = occKey
        val rid = reminderId
        val isTest = fk.startsWith("test::")

        DidaExecutors.io.execute {
            if (!isTest && fk.isNotEmpty()) {
                DidaNativeBridge.snoozeReminder(appCtx, fk, tid, ok, rid, minutes)
                AlarmScheduler.rescheduleAll(appCtx)
            }
            if (fk.isNotEmpty()) {
                cancelNotification(appCtx, fk)
            }
        }
        val toastMsg = when {
            isTest -> "测试推迟成功（不写入日程）"
            softOnlyPolicy -> "已推迟 ${minutes} 分钟"
            else -> "已推迟 ${minutes} 分钟，下次将升级为强提醒"
        }
        Toast.makeText(
            this,
            toastMsg,
            Toast.LENGTH_SHORT,
        ).show()
        finish()
    }

    private fun cancelNotification(context: Context, fk: String) {
        val nm = context.getSystemService(NotificationManager::class.java)
        nm?.cancel(AlarmScheduler.notificationIdFor(fk))
    }

    private fun startAlertEffects(isStrong: Boolean) {
        stopAlertEffects()
        val uri = RingtoneManager.getDefaultUri(
            if (isStrong) RingtoneManager.TYPE_ALARM else RingtoneManager.TYPE_NOTIFICATION,
        ) ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)

        if (uri != null) {
            try {
                val r = RingtoneManager.getRingtone(applicationContext, uri)
                if (r != null) {
                    r.audioAttributes = AudioAttributes.Builder()
                        .setUsage(
                            if (isStrong) AudioAttributes.USAGE_ALARM else AudioAttributes.USAGE_NOTIFICATION,
                        )
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build()
                    if (isStrong && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                        r.isLooping = true
                    }
                    r.play()
                    ringtone = r
                }
            } catch (_: Throwable) {
                ringtone = null
            }
        }

        if (isStrong) {
            try {
                val vib = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    getSystemService(VibratorManager::class.java)?.defaultVibrator
                } else {
                    @Suppress("DEPRECATION")
                    getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
                }
                if (vib != null && vib.hasVibrator()) {
                    val effect = VibrationEffect.createWaveform(
                        longArrayOf(0L, 450L, 350L, 450L, 1200L),
                        0,
                    )
                    vib.vibrate(effect)
                    vibrator = vib
                }
            } catch (_: Throwable) {
                vibrator = null
            }
        }

        mainHandler.postDelayed(autoSilenceRunnable, AUTO_SILENCE_MS)
    }

    private fun stopAlertEffects() {
        mainHandler.removeCallbacks(autoSilenceRunnable)
        try {
            ringtone?.stop()
        } catch (_: Throwable) {
        }
        ringtone = null

        try {
            vibrator?.cancel()
        } catch (_: Throwable) {
        }
        vibrator = null
    }

    companion object {
        private const val AUTO_SILENCE_MS = 120_000L
        private var currentInstance: WeakReference<StrongAlarmActivity>? = null

        fun dismissIfRunning() {
            val instance = synchronized(StrongAlarmActivity::class.java) {
                currentInstance?.get()
            } ?: return
            instance.runOnUiThread {
                if (!instance.isFinishing && !instance.isDestroyed) {
                    instance.actionTaken = true
                    instance.stopAlertEffects()
                    instance.finish()
                }
            }
        }
    }
}
