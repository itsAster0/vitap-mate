@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.settings

import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState

/** The browser's own prompt; [api33Only] is Android's, as every browser asks first. */
@Composable
internal actual fun rememberNotificationPermissionRequester(
    api33Only: Boolean,
    onResult: (Boolean) -> Unit,
): () -> Unit {
    val currentOnResult by rememberUpdatedState(onResult)
    return remember { { requestNotificationPermission { granted -> currentOnResult(granted) } } }
}

/** A web app's icon is its manifest's: there are none to switch between. */
internal actual fun appIconChoices(): List<AppIcon> = emptyList()

@Composable
internal actual fun rememberCurrentAppIcon(): AppIcon? = AppIcon.Yellow

@Composable
internal actual fun rememberAppIconApplier(splashStyle: (AppIcon) -> Int): suspend (AppIcon) -> Unit = remember { {} }

@Composable
internal actual fun AppIconForeground(lightHead: Boolean, foregroundRes: Int, foregroundLightRes: Int) = Unit

/** Live updates are Android's ongoing notifications; a browser has no settings page for them. */
@Composable
internal actual fun rememberOpenLiveUpdatesSettings(): () -> Unit = remember { {} }

/** A build served from this computer (the dev server) counts as debug. */
@Composable
internal actual fun isDebugBuild(): Boolean = remember { isLocalHost() }

internal actual fun isAssistantSupported(): Boolean = false

@Composable
internal actual fun rememberDynamicColorScheme(dark: Boolean): ColorScheme? = null

private fun isLocalHost(): Boolean = js(
    "['localhost', '127.0.0.1', '[::1]'].indexOf(window.location.hostname) >= 0",
)

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun requestNotificationPermission(onResult: (Boolean) -> Unit): Unit = js(
    """{
    if (!('Notification' in window)) { onResult(false); return; }
    Promise.resolve(Notification.requestPermission()).then(
      function (permission) { onResult(permission === 'granted'); },
      function () { onResult(false); }
    );
  }""",
)
