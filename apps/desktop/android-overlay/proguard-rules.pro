# CircuitForge R8 / ProGuard rules (Android release hardening)
-keep class dev.aarushships.circuitforge.** { *; }
-keep class app.tauri.** { *; }
-keep class * extends app.tauri.plugin.Plugin { *; }
-keep class androidx.core.view.** { *; }
-keepclassmembers class * {
    @android.webkit.JavascriptInterface <methods>;
}
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod
-dontwarn kotlin.**
