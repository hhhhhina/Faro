package com.didalike.app

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.widget.RemoteViews

class CalendarWidgetProvider : AppWidgetProvider() {
    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        val appCtx = context.applicationContext
        val pendingResult = goAsync()
        DidaExecutors.io.execute {
            try {
                val snapshot = DidaNativeBridge.widgetCalendarSnapshot(appCtx)
                for (widgetId in appWidgetIds) {
                    appWidgetManager.updateAppWidget(widgetId, buildRemoteViews(appCtx, snapshot))
                }
            } finally {
                pendingResult.finish()
            }
        }
    }

    private fun buildRemoteViews(
        context: Context,
        snapshot: CalendarWidgetSnapshot?,
    ): RemoteViews {
        val views = RemoteViews(context.packageName, R.layout.widget_calendar)
        val openCalendar = PendingIntent.getActivity(
            context,
            401,
            Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
                putExtra(MainActivity.EXTRA_OPEN_VIEW, "calendar")
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        views.setOnClickPendingIntent(R.id.widget_calendar_root, openCalendar)

        if (snapshot == null || snapshot.days.isEmpty()) {
            views.setTextViewText(R.id.widget_calendar_month, "周历日程")
            views.setTextViewText(R.id.widget_calendar_preview, "点击打开日历视图")
            return views
        }

        views.setTextViewText(R.id.widget_calendar_month, snapshot.monthLabel.ifBlank { "周历日程" })

        DAY_CELLS.forEachIndexed { index, ids ->
            val day = snapshot.days.getOrNull(index)
            if (day != null) {
                views.setTextViewText(ids.weekdayId, day.weekday.replace("周", ""))
                views.setTextViewText(ids.dayNumId, day.dayNum.toString())
                views.setTextViewText(
                    ids.countId,
                    if (day.count > 0) day.count.toString() else "·",
                )
                views.setTextColor(
                    ids.dayNumId,
                    if (index == 0) Color.parseColor("#FF60A5FA") else Color.parseColor("#FFF8FAFC"),
                )
                views.setTextColor(
                    ids.countId,
                    if (day.count > 0) Color.parseColor("#FF93C5FD") else Color.parseColor("#66FFFFFF"),
                )
            }
        }

        val firstWithTitles = snapshot.days.firstOrNull { it.titles.isNotEmpty() }
        val preview = if (firstWithTitles != null) {
            val prefix = if (firstWithTitles.date == snapshot.date) "今天" else "${firstWithTitles.weekday}"
            "$prefix：${firstWithTitles.titles.joinToString(" · ")}"
        } else {
            "未来 7 天暂无日程"
        }
        views.setTextViewText(R.id.widget_calendar_preview, preview)
        return views
    }

    private data class DayIds(
        val weekdayId: Int,
        val dayNumId: Int,
        val countId: Int,
    )

    companion object {
        private val DAY_CELLS = listOf(
            DayIds(R.id.cal_wd_0, R.id.cal_day_0, R.id.cal_cnt_0),
            DayIds(R.id.cal_wd_1, R.id.cal_day_1, R.id.cal_cnt_1),
            DayIds(R.id.cal_wd_2, R.id.cal_day_2, R.id.cal_cnt_2),
            DayIds(R.id.cal_wd_3, R.id.cal_day_3, R.id.cal_cnt_3),
            DayIds(R.id.cal_wd_4, R.id.cal_day_4, R.id.cal_cnt_4),
            DayIds(R.id.cal_wd_5, R.id.cal_day_5, R.id.cal_cnt_5),
            DayIds(R.id.cal_wd_6, R.id.cal_day_6, R.id.cal_cnt_6),
        )
    }
}
