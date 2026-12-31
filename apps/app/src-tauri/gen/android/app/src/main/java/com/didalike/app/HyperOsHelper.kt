package com.didalike.app

import android.Manifest
import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import androidx.core.content.ContextCompat
import org.json.JSONObject

object HyperOsHelper {
    private fun getSystemProperty(key: String): String {
        return try {
            val cls = Class.forName("android.os.SystemProperties")
            val method = cls.getMethod("get", String::class.java, String::class.java)
            (method.invoke(null, key, "") as? String).orEmpty()
        } catch (_: Throwable) {
            ""
        }
    }

    fun isXiaomiHyperOs(): Boolean {
        val mfg = Build.MANUFACTURER.orEmpty().lowercase()
        val brand = Build.BRAND.orEmpty().lowercase()
        if (mfg.contains("xiaomi") || mfg.contains("redmi") || mfg.contains("poco")) return true
        if (brand.contains("xiaomi") || brand.contains("redmi") || brand.contains("poco")) return true
        return getSystemProperty("ro.mi.os.version.name").isNotEmpty() ||
            getSystemProperty("ro.miui.ui.version.name").isNotEmpty()
    }

    fun getPermissionStatusJson(context: Context): String {
        val appCtx = context.applicationContext
        val am = appCtx.getSystemService(AlarmManager::class.java)
        val nm = appCtx.getSystemService(NotificationManager::class.java)
        val pm = appCtx.getSystemService(PowerManager::class.java)

        val exactAlarmGranted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            am?.canScheduleExactAlarms() == true
        } else {
            true
        }

        val notifEnabled = nm?.areNotificationsEnabled() == true
        val notificationsGranted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            notifEnabled &&
                ContextCompat.checkSelfPermission(
                    appCtx,
                    Manifest.permission.POST_NOTIFICATIONS,
                ) == PackageManager.PERMISSION_GRANTED
        } else {
            notifEnabled
        }

        val fullScreenIntentGranted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            nm?.canUseFullScreenIntent() == true
        } else {
            true
        }

        val batteryOptimizationIgnored = pm?.isIgnoringBatteryOptimizations(appCtx.packageName) == true
        val calendarGranted = CalendarSyncManager.hasCalendarPermissions(appCtx)

        return JSONObject()
            .put("platform", "android")
            .put("isHyperOs", isXiaomiHyperOs())
            .put("manufacturer", Build.MANUFACTURER.orEmpty())
            .put("sdkInt", Build.VERSION.SDK_INT)
            .put("exactAlarmGranted", exactAlarmGranted)
            .put("notificationsGranted", notificationsGranted)
            .put("fullScreenIntentGranted", fullScreenIntentGranted)
            .put("batteryOptimizationIgnored", batteryOptimizationIgnored)
            .put("calendarGranted", calendarGranted)
            .toString()
    }

    fun openSetting(context: Context, kind: String): Boolean {
        return when (kind) {
            "autostart" -> openAutoStartSettings(context)
            "popup" -> openBackgroundPopupSettings(context)
            "exact_alarm" -> openExactAlarmSettings(context)
            "fullscreen" -> openFullScreenIntentSettings(context)
            "battery" -> openBatterySettings(context)
            "notifications" -> openNotificationSettings(context)
            "calendar" -> openAppDetailsFallback(context)
            else -> openAppDetailsFallback(context)
        }
    }

    fun openAutoStartSettings(context: Context): Boolean {
        val candidates = listOf(
            Intent().apply {
                component = ComponentName(
                    "com.miui.securitycenter",
                    "com.miui.permcenter.autostart.AutoStartManagementActivity",
                )
            },
            Intent("miui.intent.action.OP_AUTO_START").apply {
                addCategory(Intent.CATEGORY_DEFAULT)
            },
        )
        return tryStartFirst(context, candidates) || openAppDetailsFallback(context)
    }

    fun openBackgroundPopupSettings(context: Context): Boolean {
        val candidates = listOf(
            Intent("miui.intent.action.APP_PERM_EDITOR").apply {
                setClassName(
                    "com.miui.securitycenter",
                    "com.miui.permcenter.permissions.PermissionsEditorActivity",
                )
                putExtra("extra_pkgname", context.packageName)
            },
            Intent("miui.intent.action.APP_PERM_EDITOR").apply {
                putExtra("extra_pkgname", context.packageName)
            },
        )
        return tryStartFirst(context, candidates) || openAppDetailsFallback(context)
    }

    fun openExactAlarmSettings(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val intent = Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM).apply {
                data = Uri.parse("package:${context.packageName}")
            }
            if (tryStartFirst(context, listOf(intent))) return true
        }
        return openAppDetailsFallback(context)
    }

    fun openFullScreenIntentSettings(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val intent = Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT).apply {
                data = Uri.parse("package:${context.packageName}")
            }
            if (tryStartFirst(context, listOf(intent))) return true
        }
        return openNotificationSettings(context)
    }

    @SuppressLint("BatteryLife")
    fun openBatterySettings(context: Context): Boolean {
        val candidates = listOf(
            Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                data = Uri.parse("package:${context.packageName}")
            },
            Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS),
        )
        return tryStartFirst(context, candidates) || openAppDetailsFallback(context)
    }

    fun openNotificationSettings(context: Context): Boolean {
        val intent = Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).apply {
            putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
        }
        return tryStartFirst(context, listOf(intent)) || openAppDetailsFallback(context)
    }

    private fun openAppDetailsFallback(context: Context): Boolean {
        val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
            data = Uri.parse("package:${context.packageName}")
        }
        return tryStartFirst(context, listOf(intent))
    }

    private fun tryStartFirst(context: Context, intents: List<Intent>): Boolean {
        for (raw in intents) {
            try {
                raw.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                context.startActivity(raw)
                return true
            } catch (_: Throwable) {
                // Continue to fallback candidate.
            }
        }
        return false
    }
}
