package vitapmate.features.settings

import android.Manifest
import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings as AndroidSettings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StyleRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import vitapmate.data.offMain
import vitapmate.ui.startSafely

@Composable
internal actual fun rememberNotificationPermissionRequester(
    api33Only: Boolean,
    onResult: (Boolean) -> Unit,
): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission(), onResult)
    return remember(launcher, api33Only) {
        {
            if (!api33Only || Build.VERSION.SDK_INT >= 33) {
                launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
}

internal actual fun appIconChoices(): List<AppIcon> = AppIcon.entries

private fun AppIcon.component(context: Context) = ComponentName(context, "vitapmate.Icon$name")

suspend fun currentAppIcon(context: Context): AppIcon = offMain("ui.settings", "icon read") {
    AppIcon.entries.firstOrNull {
        context.packageManager.getComponentEnabledSetting(it.component(context)) == PackageManager.COMPONENT_ENABLED_STATE_ENABLED
    }
} ?: AppIcon.Yellow

suspend fun applyAppIcon(context: Context, icon: AppIcon, splashStyle: (AppIcon) -> Int) {
    offMain("ui.settings", "icon set") {
        // The new one first, so the app always has a launcher entry.
        (listOf(icon) + (AppIcon.entries - icon)).forEach {
            val state = if (it == icon) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED
            context.packageManager.setComponentEnabledSetting(it.component(context), state, PackageManager.DONT_KILL_APP)
        }
    } ?: return
    generateSequence(context) { (it as? ContextWrapper)?.baseContext }
        .filterIsInstance<Activity>()
        .firstOrNull()
        ?.let { syncAppIconSplash(it, splashStyle(icon)) }
}

/**
 * Puts [splash] behind the splash mascot from the next start on (Android keeps it).
 * API 33+; older phones keep the yellow.
 */
fun syncAppIconSplash(activity: Activity, @StyleRes splash: Int) {
    if (Build.VERSION.SDK_INT >= 33) runCatching { activity.splashScreen.setSplashScreenTheme(splash) }
}

@Composable
internal actual fun rememberCurrentAppIcon(): AppIcon? {
    val context = LocalContext.current
    var icon by remember { mutableStateOf<AppIcon?>(null) }
    LaunchedEffect(context) { icon = currentAppIcon(context) }
    return icon
}

@Composable
internal actual fun rememberAppIconApplier(splashStyle: (AppIcon) -> Int): suspend (AppIcon) -> Unit {
    val context = LocalContext.current
    return remember(context, splashStyle) { { icon -> applyAppIcon(context, icon, splashStyle) } }
}

@Composable
internal actual fun AppIconForeground(lightHead: Boolean, foregroundRes: Int, foregroundLightRes: Int) {
    val res = if (lightHead) foregroundLightRes else foregroundRes
    if (res != 0) {
        Image(painterResource(res), null, Modifier.requiredSize(72.dp))
    }
}

fun openLiveUpdatesSettings(context: Context) {
    context.startSafely(
        Intent(AndroidSettings.ACTION_APP_NOTIFICATION_PROMOTION_SETTINGS)
            .putExtra(AndroidSettings.EXTRA_APP_PACKAGE, context.packageName),
        "ui.settings",
    )
}

@Composable
internal actual fun rememberOpenLiveUpdatesSettings(): () -> Unit {
    val context = LocalContext.current
    return remember(context) { { openLiveUpdatesSettings(context) } }
}

@Composable
internal actual fun isDebugBuild(): Boolean {
    val context = LocalContext.current
    return remember(context) { context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0 }
}

internal actual fun isAssistantSupported(): Boolean = Build.VERSION.SDK_INT >= 36

@Composable
internal actual fun rememberDynamicColorScheme(dark: Boolean): ColorScheme? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return null
    val context = LocalContext.current
    return if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
}
