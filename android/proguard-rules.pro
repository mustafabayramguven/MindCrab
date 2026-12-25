# Both apps' release builds: unused code goes, names stay. WorkManager and the widgets keep
# class names on the phone between updates, and crash reports stay readable.
-dontobfuscate

# JNA and the UniFFI bindings are looked up by name from native code.
-dontwarn java.awt.**
-keep class com.sun.jna.** { *; }
-keep class app.mindcrab.core.** { *; }

# Widget taps create these by name.
-keep class * implements androidx.glance.appwidget.action.ActionCallback { <init>(); }
