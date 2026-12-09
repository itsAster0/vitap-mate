@file:OptIn(ExperimentalNativeApi::class)

package vitapmate.features.settings

import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import kotlin.experimental.ExperimentalNativeApi
import kotlin.native.Platform
import platform.UserNotifications.UNAuthorizationOptionAlert
import platform.UserNotifications.UNAuthorizationOptionBadge
import platform.UserNotifications.UNAuthorizationOptionSound
import platform.UserNotifications.UNUserNotificationCenter
import vitapmate.platform.postMain

@Composable
internal actual fun rememberNotificationPermissionRequester(
    api33Only: Boolean,
    onResult: (Boolean) -> Unit,
): () -> Unit {
    val currentOnResult by rememberUpdatedState(onResult)
    return remember {
        {
            val options = UNAuthorizationOptionAlert or UNAuthorizationOptionBadge or UNAuthorizationOptionSound
            UNUserNotificationCenter.currentNotificationCenter().requestAuthorizationWithOptions(options) { granted, _ ->
                postMain { currentOnResult(granted) }
            }
        }
    }
}

internal actual fun appIconChoices(): List<AppIcon> = emptyList()

@Composable
internal actual fun rememberCurrentAppIcon(): AppIcon? = AppIcon.Yellow

@Composable
internal actual fun rememberAppIconApplier(splashStyle: (AppIcon) -> Int): suspend (AppIcon) -> Unit = remember { {} }

@Composable
internal actual fun AppIconForeground(lightHead: Boolean, foregroundRes: Int, foregroundLightRes: Int) = Unit

@Composable
internal actual fun rememberOpenLiveUpdatesSettings(): () -> Unit = remember { {} }

@Composable
internal actual fun isDebugBuild(): Boolean = Platform.isDebugBinary

internal actual fun isAssistantSupported(): Boolean = false

@Composable
internal actual fun rememberDynamicColorScheme(dark: Boolean): ColorScheme? = null
