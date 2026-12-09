package vitapmate.features.settings

import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.Composable

@Composable
internal expect fun rememberNotificationPermissionRequester(
    api33Only: Boolean = false,
    onResult: (Boolean) -> Unit,
): () -> Unit

internal expect fun appIconChoices(): List<AppIcon>

@Composable
internal expect fun rememberCurrentAppIcon(): AppIcon?

@Composable
internal expect fun rememberAppIconApplier(splashStyle: (AppIcon) -> Int): suspend (AppIcon) -> Unit

@Composable
internal expect fun AppIconForeground(lightHead: Boolean, foregroundRes: Int, foregroundLightRes: Int)

@Composable
internal expect fun rememberOpenLiveUpdatesSettings(): () -> Unit

@Composable
internal expect fun isDebugBuild(): Boolean

internal expect fun isAssistantSupported(): Boolean

@Composable
internal expect fun rememberDynamicColorScheme(dark: Boolean): ColorScheme?
