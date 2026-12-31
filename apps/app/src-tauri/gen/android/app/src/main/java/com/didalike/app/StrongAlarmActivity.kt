package com.didalike.app

import android.app.KeyguardManager
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.media.Ringtone
import android.media.RingtoneManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.view.View
import android.view.WindowManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.widget.AppCompatButton
import java.io.File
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
    private var renderedTitle: String = ""
    private var renderedBody: String = ""
    private var mode: String = "strong"
    private var escalatedStrong: Boolean = false
    private var softOnlyPolicy: Boolean = false
    private var snoozePresets: List<Int> = listOf(10, 20, 30, 60)
    private var autoEscalate: Boolean = true
    private var defaultFocusMinutes: Int = 25
    private var defaultIcebreakerMinutes: Int = 5
    private var strongSoundPreset: String = "alarm_pulse"
    private var customSoundFile: String = ""
    private var soundVolume: Double = 0.8

    private var ringtone: Ringtone? = null
    private var mediaPlayer: MediaPlayer? = null
    private var vibrator: Vibrator? = null
    private val snoozeButtons = mutableListOf<Button>()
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
        renderedTitle = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_RENDERED_TITLE).orEmpty()
        renderedBody = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_RENDERED_BODY).orEmpty()
        mode = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_MODE).orEmpty().ifBlank { "strong" }
        escalatedStrong = sourceIntent?.getBooleanExtra(AlarmScheduler.EXTRA_ESCALATED_STRONG, false) ?: false
        softOnlyPolicy = sourceIntent?.getBooleanExtra(AlarmScheduler.EXTRA_SOFT_ONLY, false) ?: false
        snoozePresets = sourceIntent?.getIntArrayExtra(AlarmScheduler.EXTRA_SNOOZE_PRESETS)
            ?.filter { it > 0 }
            ?.distinct()
            ?.take(6)
            ?.takeIf { it.isNotEmpty() }
            ?: listOf(10, 20, 30, 60)
        autoEscalate = sourceIntent?.getBooleanExtra(AlarmScheduler.EXTRA_AUTO_ESCALATE, true) ?: true
        defaultFocusMinutes = (sourceIntent?.getIntExtra(AlarmScheduler.EXTRA_DEFAULT_FOCUS_MIN, 25) ?: 25).coerceIn(5, 180)
        defaultIcebreakerMinutes = (sourceIntent?.getIntExtra(AlarmScheduler.EXTRA_DEFAULT_ICEBREAKER_MIN, 5) ?: 5).coerceIn(1, 30)
        strongSoundPreset = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_STRONG_SOUND_PRESET).orEmpty().ifBlank { "alarm_pulse" }
        customSoundFile = sourceIntent?.getStringExtra(AlarmScheduler.EXTRA_CUSTOM_SOUND_FILE).orEmpty()
        val rawVolume = sourceIntent?.getDoubleExtra(AlarmScheduler.EXTRA_SOUND_VOLUME, 0.8) ?: 0.8
        soundVolume = if (rawVolume.isFinite()) rawVolume.coerceIn(0.0, 1.0) else 0.8

        val isStrong = mode == "strong" || escalatedStrong
        val shouldEscalateHint = autoEscalate && !softOnlyPolicy
        val badgeView = findViewById<TextView>(R.id.tv_alarm_badge)
        val timeView = findViewById<TextView>(R.id.tv_alarm_time)
        val titleView = findViewById<TextView>(R.id.tv_alarm_title)
        val bodyView = findViewById<TextView>(R.id.tv_alarm_body)
        val hintView = findViewById<TextView>(R.id.tv_alarm_hint)
        val focusButton = findViewById<Button>(R.id.btn_start_focus)
        val icebreakerButton = findViewById<Button>(R.id.btn_start_icebreaker)
        val snoozeHeaderView = findViewById<TextView>(R.id.tv_snooze_header)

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
        titleView.text = renderedTitle.ifBlank { taskTitle }
        if (renderedBody.isNotBlank()) {
            bodyView.text = renderedBody
            bodyView.visibility = View.VISIBLE
        } else {
            bodyView.text = ""
            bodyView.visibility = View.GONE
        }
        hintView.text = when {
            isStrong -> "开始专注将立即关闭本次提醒并进入番茄钟"
            shouldEscalateHint -> "稍后提醒将在下次自动升级为强提醒"
            else -> "点击开始专注进入番茄钟，或稍后再次提醒"
        }
        focusButton.text = "开始专注（${defaultFocusMinutes} 分钟）"
        icebreakerButton.text = "先试 ${defaultIcebreakerMinutes} 分钟破冰"
        snoozeHeaderView.text = if (shouldEscalateHint) {
            "推迟提醒（下次自动升级强提醒）"
        } else {
            "推迟提醒"
        }
        renderSnoozeButtons()

        // Cancel the fallback notification as soon as the overlay is genuinely shown so
        // StrongAlarmActivity is the sole audio source without muting blocked BAL launches.
        if (fireKey.isNotEmpty()) {
            cancelNotification(applicationContext, fireKey)
        }
        startAlertEffects(isStrong)
    }

    private fun dpToPx(dp: Int): Int {
        return (dp * resources.displayMetrics.density + 0.5f).toInt()
    }

    private fun renderSnoozeButtons() {
        val container = findViewById<LinearLayout>(R.id.ll_snooze_container)
        container.removeAllViews()
        snoozeButtons.clear()

        val rows = if (snoozePresets.size <= 4) {
            listOf(snoozePresets)
        } else {
            snoozePresets.chunked((snoozePresets.size + 1) / 2)
        }
        val heightPx = dpToPx(40)
        val gapPx = dpToPx(4)
        val rowTopGapPx = dpToPx(8)

        rows.forEachIndexed { rowIndex, rowItems ->
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT,
                ).apply {
                    if (rowIndex > 0) {
                        topMargin = rowTopGapPx
                    }
                }
            }
            rowItems.forEachIndexed { colIndex, minutes ->
                val btn = AppCompatButton(this).apply {
                    text = "${minutes} 分钟"
                    textSize = 12f
                    maxLines = 1
                    isAllCaps = false
                    stateListAnimator = null
                    setTextColor(0xFFF8FAFC.toInt())
                    setBackgroundResource(R.drawable.bg_pill_glass)
                    setPadding(dpToPx(4), 0, dpToPx(4), 0)
                    isEnabled = !actionTaken
                    layoutParams = LinearLayout.LayoutParams(0, heightPx, 1f).apply {
                        if (colIndex > 0) marginStart = gapPx
                        if (colIndex < rowItems.lastIndex) marginEnd = gapPx
                    }
                    setOnClickListener { handleSnooze(minutes.toLong()) }
                }
                snoozeButtons.add(btn)
                row.addView(btn)
            }
            container.addView(row)
        }
    }

    private fun setActionButtonsEnabled(enabled: Boolean) {
        val ids = listOf(
            R.id.btn_start_focus,
            R.id.btn_start_icebreaker,
            R.id.btn_complete_task,
            R.id.btn_dismiss_alarm,
        )
        for (id in ids) {
            findViewById<Button>(id)?.isEnabled = enabled
        }
        for (btn in snoozeButtons) {
            btn.isEnabled = enabled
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

        findViewById<Button>(R.id.btn_start_icebreaker).setOnClickListener {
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
                DidaNativeBridge.startIcebreaker5m(appCtx, tid, title)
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
                    CalendarSyncManager.syncNow(appCtx)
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
            softOnlyPolicy || !autoEscalate -> "已推迟 ${minutes} 分钟"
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
        if (isStrong) {
            when (strongSoundPreset) {
                "silent" -> {
                    // Keep vibration without audio.
                }
                "custom" -> {
                    if (!playCustomSoundFile(customSoundFile, soundVolume)) {
                        playSystemRingtone(isStrong = true)
                    }
                }
                else -> playSystemRingtone(isStrong = true)
            }
        } else {
            playSystemRingtone(isStrong = false)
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

    private fun playCustomSoundFile(rawFilename: String, volume: Double): Boolean {
        val safeName = rawFilename.trim()
        if (
            safeName.isEmpty() ||
            safeName.contains('/') ||
            safeName.contains('\\') ||
            safeName.contains("..") ||
            safeName.contains('\u0000') ||
            File(safeName).name != safeName
        ) {
            return false
        }
        val soundsDir = File(applicationContext.dataDir, "sounds")
        val candidate = File(soundsDir, safeName)
        if (!candidate.exists() || !candidate.isFile) {
            return false
        }
        var mp: MediaPlayer? = null
        return try {
            val canonicalDir = soundsDir.canonicalFile
            val canonicalFile = candidate.canonicalFile
            if (canonicalFile.parentFile != canonicalDir) {
                return false
            }
            val vol = volume.toFloat().coerceIn(0f, 1f)
            mp = MediaPlayer().apply {
                setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ALARM)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build(),
                )
                setDataSource(canonicalFile.absolutePath)
                isLooping = true
                setVolume(vol, vol)
                prepare()
                start()
            }
            mediaPlayer = mp
            true
        } catch (_: Throwable) {
            try {
                mp?.release()
            } catch (_: Throwable) {
            }
            mediaPlayer = null
            false
        }
    }

    private fun playSystemRingtone(isStrong: Boolean) {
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
    }

    private fun stopAlertEffects() {
        mainHandler.removeCallbacks(autoSilenceRunnable)
        try {
            mediaPlayer?.let { mp ->
                try {
                    if (mp.isPlaying) {
                        mp.stop()
                    }
                } catch (_: Throwable) {
                }
                mp.release()
            }
        } catch (_: Throwable) {
        }
        mediaPlayer = null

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
