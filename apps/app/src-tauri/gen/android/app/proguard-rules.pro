# Preserve FaroNativeBridge class and JNI native methods.
-keep class com.faro.app.FaroNativeBridge { *; }
-keepclasseswithmembernames class com.faro.app.FaroNativeBridge {
    native <methods>;
}

# Preserve WebView JavascriptInterface annotations and bridge methods.
-keepattributes *Annotation*
-keep class com.faro.app.AndroidHyperOsJsBridge { *; }
-keepclassmembers class com.faro.app.** {
    @android.webkit.JavascriptInterface <methods>;
}

# Preserve Tauri Android bridge classes and WebView/JNI callbacks.
-keep class app.tauri.** { *; }
-keepclassmembers class app.tauri.** {
    native <methods>;
    @android.webkit.JavascriptInterface <methods>;
}

# Preserve Android components registered in AndroidManifest.xml.
-keep public class * extends android.app.Activity
-keep public class * extends android.app.Service
-keep public class * extends android.content.BroadcastReceiver
-keep public class * extends android.appwidget.AppWidgetProvider
-keep class com.faro.app.** extends android.app.Activity { *; }
-keep class com.faro.app.** extends android.app.Service { *; }
-keep class com.faro.app.** extends android.content.BroadcastReceiver { *; }
-keep class com.faro.app.** extends android.appwidget.AppWidgetProvider { *; }

# Keep stack trace line numbers for crash diagnostics.
-keepattributes SourceFile,LineNumberTable
