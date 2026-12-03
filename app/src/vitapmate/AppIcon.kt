package vitapmate

import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.os.Build
import androidx.compose.ui.graphics.Color
import vitapmate.data.offMain

/**
 * The launcher icons (Settings → Appearance → App icon): the mascot on a flat colour. Each is an
 * `activity-alias` of [MainActivity] in the manifest (`vitapmate.Icon<name>`); exactly one is
 * enabled, and Android's own record of that is the setting. The launcher may take a few seconds
 * to redraw, and moves the icon to a free spot on some phones.
 */
enum class AppIcon(val background: Color, val lightHead: Boolean, private val splash: Int) {
    Yellow(Color(0xFFFFD60A), false, 0),
    Orange(Color(0xFFFF5A1F), true, R.style.Splash_Orange),
    Green(Color(0xFF00B869), true, R.style.Splash_Green),
    Blue(Color(0xFF1A73E8), true, R.style.Splash_Blue),
    White(Color(0xFFFFFFFF), false, R.style.Splash_White),
    ;

    private fun component(context: Context) = ComponentName(context, "vitapmate.Icon$name")

    companion object {
        /** The enabled icon (the manifest enables [Yellow]), off the main thread; [Yellow] when Android won't say. */
        suspend fun current(context: Context): AppIcon = offMain("ui.settings", "icon read") {
            entries.firstOrNull { context.packageManager.getComponentEnabledSetting(it.component(context)) == PackageManager.COMPONENT_ENABLED_STATE_ENABLED }
        } ?: Yellow

        /** Enables [icon]'s launcher entry and disables the others, without closing the app. */
        suspend fun set(context: Context, icon: AppIcon) {
            offMain("ui.settings", "icon set") {
                // The new one first, so the app always has a launcher entry.
                (listOf(icon) + (entries - icon)).forEach {
                    val state = if (it == icon) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED
                    context.packageManager.setComponentEnabledSetting(it.component(context), state, PackageManager.DONT_KILL_APP)
                }
            } ?: return
            generateSequence(context) { (it as? ContextWrapper)?.baseContext }.filterIsInstance<Activity>().firstOrNull()?.let { syncSplash(it, icon) }
        }

        /**
         * Puts [icon]'s colour behind the splash mascot from the next start on (Android keeps it).
         * API 33+; older phones keep the yellow.
         */
        fun syncSplash(activity: Activity, icon: AppIcon) {
            if (Build.VERSION.SDK_INT >= 33) runCatching { activity.splashScreen.setSplashScreenTheme(icon.splash) }
        }
    }
}
