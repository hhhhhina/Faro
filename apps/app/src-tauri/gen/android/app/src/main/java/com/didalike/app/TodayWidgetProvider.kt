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

class TodayWidgetProvider : AppWidgetProvider() {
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
        val appCtx = context.applicationContext
        when (intent.action) {
            ACTION_COMPLETE_TASK -> {
                val taskId = intent.getStringExtra(EXTRA_TASK_ID).orEmpty()
                val occKey = intent.getStringExtra(EXTRA_OCCURRENCE_KEY).orEmpty()
                if (taskId.isEmpty()) return
                val pendingResult = goAsync()
                DidaExecutors.io.execute {
                    try {
                        DidaNativeBridge.completeTaskOrOccurrence(appCtx, taskId, occKey)
                        AlarmScheduler.rescheduleAll(appCtx)
                        WidgetRefresh.refreshAll(appCtx)
                    } finally {
                        pendingResult.finish()
                    }
                }
            }

            ACTION_REFRESH -> {
                val pendingResult = goAsync()
                DidaExecutors.io.execute {
                    try {
                        val mgr = AppWidgetManager.getInstance(appCtx)
                        val ids = mgr.getAppWidgetIds(ComponentName(appCtx, TodayWidgetProvider::class.java))
                        if (ids.isNotEmpty()) {
                            updateWidgetsSync(appCtx, mgr, ids)
                        }
                    } finally {
                        pendingResult.finish()
                    }
                }
            }
        }
    }

    private fun updateWidgetsSync(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        val snapshot = DidaNativeBridge.widgetTodaySnapshot(context)
        val wishSummary = DidaNativeBridge.getWishSummary(context)
        for (widgetId in appWidgetIds) {
            val views = buildRemoteViews(context, snapshot, wishSummary)
            appWidgetManager.updateAppWidget(widgetId, views)
        }
    }

    private fun buildRemoteViews(
        context: Context,
        snapshot: TodayWidgetSnapshot?,
        wishSummary: WishSummarySnapshot?,
    ): RemoteViews {
        val views = RemoteViews(context.packageName, R.layout.widget_today)

        val wishBadgeText = when {
            wishSummary == null -> null
            wishSummary.lockedT3Title != null ->
                "✦ ${wishSummary.spendBalance} · 梦想 ${wishSummary.t3ProgressPct}%"
            wishSummary.spendBalance > 0L || wishSummary.dreamBalance > 0L ->
                "✦ ${wishSummary.spendBalance}分"
            else -> null
        }
        if (wishBadgeText != null) {
            views.setTextViewText(R.id.widget_today_wish_badge, wishBadgeText)
            views.setViewVisibility(R.id.widget_today_wish_badge, View.VISIBLE)
        } else {
            views.setViewVisibility(R.id.widget_today_wish_badge, View.GONE)
        }

        val openToday = PendingIntent.getActivity(
            context,
            201,
            Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
                putExtra(MainActivity.EXTRA_OPEN_VIEW, "today")
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val openQuickAdd = PendingIntent.getActivity(
            context,
            202,
            Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
                putExtra(MainActivity.EXTRA_OPEN_VIEW, "quick_add")
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val refreshPending = PendingIntent.getBroadcast(
            context,
            203,
            Intent(context, TodayWidgetProvider::class.java).apply { action = ACTION_REFRESH },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        views.setOnClickPendingIntent(R.id.widget_today_header, openToday)
        views.setOnClickPendingIntent(R.id.widget_today_add, openQuickAdd)
        views.setOnClickPendingIntent(R.id.widget_today_refresh, refreshPending)

        if (snapshot == null) {
            views.setTextViewText(R.id.widget_today_stats, "点击打开")
            views.setViewVisibility(R.id.widget_today_empty, View.VISIBLE)
            views.setTextViewText(R.id.widget_today_empty, "暂无法读取今日待办")
            for (row in ROWS) {
                views.setViewVisibility(row.containerId, View.GONE)
            }
            return views
        }

        val statsText = buildString {
            if (snapshot.overdueCount > 0) {
                append("逾期 ${snapshot.overdueCount} · ")
            }
            append("待办 ${snapshot.todayCount} · 完成 ${snapshot.doneTodayCount}")
        }
        views.setTextViewText(R.id.widget_today_stats, statsText)

        if (snapshot.items.isEmpty()) {
            views.setViewVisibility(R.id.widget_today_empty, View.VISIBLE)
            views.setTextViewText(R.id.widget_today_empty, "今日任务已全部清空 ✨")
            for (row in ROWS) {
                views.setViewVisibility(row.containerId, View.GONE)
            }
            return views
        }

        views.setViewVisibility(R.id.widget_today_empty, View.GONE)
        ROWS.forEachIndexed { index, row ->
            val item = snapshot.items.getOrNull(index)
            if (item == null) {
                views.setViewVisibility(row.containerId, View.GONE)
            } else {
                views.setViewVisibility(row.containerId, View.VISIBLE)
                views.setTextViewText(row.titleId, item.title)
                views.setTextColor(
                    row.titleId,
                    if (item.isOverdue) Color.parseColor("#FFFFB4AB") else Color.parseColor("#FFF8FAFC"),
                )
                val meta = when {
                    item.isOverdue && !item.timeLabel.isNullOrEmpty() -> "逾期 ${item.timeLabel}"
                    item.isOverdue -> "逾期"
                    !item.timeLabel.isNullOrEmpty() -> item.timeLabel
                    else -> ""
                }
                views.setTextViewText(row.timeId, meta)
                views.setViewVisibility(row.timeId, if (meta.isNotEmpty()) View.VISIBLE else View.GONE)

                val completeIntent = Intent(context, TodayWidgetProvider::class.java).apply {
                    action = ACTION_COMPLETE_TASK
                    putExtra(EXTRA_TASK_ID, item.id)
                    putExtra(EXTRA_OCCURRENCE_KEY, item.occurrenceKey.orEmpty())
                }
                val completePending = PendingIntent.getBroadcast(
                    context,
                    300 + index,
                    completeIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
                views.setOnClickPendingIntent(row.checkId, completePending)
                views.setOnClickPendingIntent(row.titleId, openToday)
            }
        }
        return views
    }

    private data class RowIds(
        val containerId: Int,
        val checkId: Int,
        val titleId: Int,
        val timeId: Int,
    )

    companion object {
        const val ACTION_COMPLETE_TASK = "com.didalike.app.widget.ACTION_COMPLETE_TASK"
        const val ACTION_REFRESH = "com.didalike.app.widget.ACTION_REFRESH_TODAY"
        const val EXTRA_TASK_ID = "task_id"
        const val EXTRA_OCCURRENCE_KEY = "occurrence_key"

        private val ROWS = listOf(
            RowIds(R.id.today_row_0, R.id.today_check_0, R.id.today_title_0, R.id.today_time_0),
            RowIds(R.id.today_row_1, R.id.today_check_1, R.id.today_title_1, R.id.today_time_1),
            RowIds(R.id.today_row_2, R.id.today_check_2, R.id.today_title_2, R.id.today_time_2),
            RowIds(R.id.today_row_3, R.id.today_check_3, R.id.today_title_3, R.id.today_time_3),
            RowIds(R.id.today_row_4, R.id.today_check_4, R.id.today_title_4, R.id.today_time_4),
        )
    }
}
