package com.didalike.app

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.view.View
import android.widget.RemoteViews

class HabitWidgetProvider : AppWidgetProvider() {
    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        val appCtx = context.applicationContext
        val pendingResult = goAsync()
        DidaExecutors.io.execute {
            try {
                updateWidgetsSync(appCtx, appWidgetManager, appWidgetIds)
            } finally {
                pendingResult.finish()
            }
        }
    }

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        if (intent.action != ACTION_CHECKIN_HABIT) return
        val habitId = intent.getStringExtra(EXTRA_HABIT_ID).orEmpty()
        if (habitId.isEmpty()) return

        val appCtx = context.applicationContext
        val pendingResult = goAsync()
        DidaExecutors.io.execute {
            try {
                DidaNativeBridge.habitCheckin(appCtx, habitId, DidaNativeBridge.todayDateString(), 1)
                val mgr = AppWidgetManager.getInstance(appCtx)
                val ids = mgr.getAppWidgetIds(ComponentName(appCtx, HabitWidgetProvider::class.java))
                if (ids.isNotEmpty()) {
                    updateWidgetsSync(appCtx, mgr, ids)
                }
            } finally {
                pendingResult.finish()
            }
        }
    }

    private fun updateWidgetsSync(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        val snapshot = DidaNativeBridge.widgetHabitsSnapshot(context)
        for (widgetId in appWidgetIds) {
            appWidgetManager.updateAppWidget(widgetId, buildRemoteViews(context, snapshot))
        }
    }

    private fun buildRemoteViews(
        context: Context,
        snapshot: HabitsWidgetSnapshot?,
    ): RemoteViews {
        val views = RemoteViews(context.packageName, R.layout.widget_habits)
        val openHabits = PendingIntent.getActivity(
            context,
            501,
            Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
                putExtra(MainActivity.EXTRA_OPEN_VIEW, "habits")
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        views.setOnClickPendingIntent(R.id.widget_habits_header, openHabits)

        if (snapshot == null) {
            views.setTextViewText(R.id.widget_habits_stats, "0/0")
            views.setViewVisibility(R.id.widget_habits_empty, View.VISIBLE)
            for (row in ROWS) {
                views.setViewVisibility(row.containerId, View.GONE)
            }
            return views
        }

        views.setTextViewText(
            R.id.widget_habits_stats,
            "${snapshot.completedCount}/${snapshot.totalCount}",
        )

        if (snapshot.items.isEmpty()) {
            views.setViewVisibility(R.id.widget_habits_empty, View.VISIBLE)
            views.setTextViewText(R.id.widget_habits_empty, "暂无习惯，点击创建")
            for (row in ROWS) {
                views.setViewVisibility(row.containerId, View.GONE)
            }
            return views
        }

        views.setViewVisibility(R.id.widget_habits_empty, View.GONE)
        ROWS.forEachIndexed { index, row ->
            val item = snapshot.items.getOrNull(index)
            if (item == null) {
                views.setViewVisibility(row.containerId, View.GONE)
            } else {
                views.setViewVisibility(row.containerId, View.VISIBLE)
                views.setTextViewText(row.nameId, item.name)
                views.setTextViewText(
                    row.progressId,
                    "${item.todayCount}/${item.targetCount} · 🔥${item.currentStreak}",
                )
                views.setTextViewText(row.btnId, if (item.completed) "已打卡" else "+1")
                views.setTextColor(
                    row.btnId,
                    if (item.completed) Color.parseColor("#FF93C5FD") else Color.parseColor("#FFFFFFFF"),
                )
                views.setInt(
                    row.btnId,
                    "setBackgroundResource",
                    if (item.completed) R.drawable.bg_pill_glass else R.drawable.bg_pill_accent,
                )

                val checkinIntent = Intent(context, HabitWidgetProvider::class.java).apply {
                    action = ACTION_CHECKIN_HABIT
                    putExtra(EXTRA_HABIT_ID, item.id)
                }
                val checkinPending = PendingIntent.getBroadcast(
                    context,
                    600 + index + (item.id.hashCode() and 0x0fff),
                    checkinIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                views.setOnClickPendingIntent(row.btnId, checkinPending)
                views.setOnClickPendingIntent(row.nameId, openHabits)
            }
        }
        return views
    }

    private data class HabitRowIds(
        val containerId: Int,
        val nameId: Int,
        val progressId: Int,
        val btnId: Int,
    )

    companion object {
        const val ACTION_CHECKIN_HABIT = "com.didalike.app.widget.ACTION_CHECKIN_HABIT"
        const val EXTRA_HABIT_ID = "habit_id"

        private val ROWS = listOf(
            HabitRowIds(R.id.habit_row_0, R.id.habit_name_0, R.id.habit_progress_0, R.id.habit_btn_0),
            HabitRowIds(R.id.habit_row_1, R.id.habit_name_1, R.id.habit_progress_1, R.id.habit_btn_1),
            HabitRowIds(R.id.habit_row_2, R.id.habit_name_2, R.id.habit_progress_2, R.id.habit_btn_2),
            HabitRowIds(R.id.habit_row_3, R.id.habit_name_3, R.id.habit_progress_3, R.id.habit_btn_3),
        )
    }
}
