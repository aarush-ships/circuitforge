# CircuitForge R8 / ProGuard rules (Android release hardening)
-keep class dev.aarushships.circuitforge.** { *; }
-keep class app.tauri.** { *; }
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod
-dontwarn kotlin.**
