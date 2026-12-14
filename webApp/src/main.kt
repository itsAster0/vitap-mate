@file:OptIn(ExperimentalWasmJsInterop::class)

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.window.ComposeViewport
import kotlinx.coroutines.launch
import vitapmate.App
import vitapmate.LocalHostAppActions
import vitapmate.LocalOpenRequest
import vitapmate.OpenRequest
import vitapmate.WebHostAppActions
import vitapmate.appThemeRegistry
import vitapmate.core.ThemeMode
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.Foreground
import vitapmate.data.Settings
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.features.account.CookieConsentDialog
import vitapmate.features.account.HandoverSheet
import vitapmate.features.account.RegnoSheet
import vitapmate.features.docs.MessImportHost
import vitapmate.features.docs.messFeature
import vitapmate.ui.AppTheme
import vitapmate.ui.Palette
import vitapmate.ui.system.DesignConfig

/** Same shape as iOS's `viewController()`: start the Rust core, then the shared shell. */
@OptIn(ExperimentalComposeUiApi::class)
fun main() {
    // VTOP allows no cross-origin calls, so the page reaches it through this origin's /_vtop (the edge Caddy).
    AppCore.startWeb(proxyOrigin = "${webOrigin()}/_vtop")
    AppScope.launch { attempt { coreFlow("account.follow") { core, f -> core.followAccount(f) } } }
    followVisibility { visible -> if (visible) Foreground.started() else Foreground.stopped() }
    if (isVisible()) Foreground.started()
    // An installed app asks the browser not to evict its cache and saved files under storage pressure.
    if (isStandalone()) requestPersistentStorage()
    ComposeViewport("ComposeTarget") {
        val openRequest = remember { OpenRequest() }
        val s = Settings.current
        val dark = when (s.themeMode) {
            ThemeMode.SYSTEM -> isSystemInDarkTheme()
            ThemeMode.LIGHT -> false
            ThemeMode.DARK -> true
        }
        val choice = s.colorChoice
        val designConfig = remember(s.designConfig) { DesignConfig.decode(s.designConfig) }
        AppTheme(
            dark = dark,
            palette = if (choice == Settings.WALLPAPER) Palette.Default else Palette.entries.firstOrNull { it.name == choice } ?: Palette.Default,
            pureBlack = s.pureBlack,
            fontRes = WebHostAppActions.appFontRes,
            designConfig = designConfig,
            registry = appThemeRegistry,
        ) {
            val own = LocalDensity.current
            val density = remember(own, s.displaySize) {
                if (s.displaySize == 0) own else Density(own.density * s.displaySize / 100f, own.fontScale)
            }
            CompositionLocalProvider(
                LocalHostAppActions provides WebHostAppActions,
                LocalOpenRequest provides openRequest,
                LocalDensity provides density,
            ) {
                WebHostAppActions.BindBrowserBack()
                App()
                MessImportHost { openRequest.screen = messFeature.id }
                CookieConsentDialog()
                RegnoSheet()
                HandoverSheet()
            }
        }
    }
}

private fun webOrigin(): String = js("window.location.origin")

private fun isVisible(): Boolean = js("document.visibilityState === 'visible'")

@Suppress("UnusedParameter") // The JavaScript body reads it.
private fun followVisibility(onChange: (Boolean) -> Unit): Unit = js(
    """{
    document.addEventListener('visibilitychange', function () { onChange(document.visibilityState === 'visible'); });
  }""",
)

private fun isStandalone(): Boolean = js(
    "window.matchMedia('(display-mode: standalone)').matches || window.navigator.standalone === true",
)

/** Best effort: browsers that can't or won't persist just keep best-effort storage. */
private fun requestPersistentStorage(): Unit = js(
    """{
    if (navigator.storage && navigator.storage.persist) {
      navigator.storage.persisted().then(function (kept) { if (!kept) return navigator.storage.persist(); }).catch(function () {});
    }
  }""",
)
