package vitapmate

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.window.ComposeUIViewController
import platform.UIKit.UIViewController
import vitapmate.core.ThemeMode
import vitapmate.data.Settings
import vitapmate.features.account.CookieConsentDialog
import vitapmate.features.account.HandoverSheet
import vitapmate.features.account.RegnoSheet
import vitapmate.features.docs.MessImportHost
import vitapmate.features.docs.messFeature
import vitapmate.ui.AppTheme
import vitapmate.ui.Palette
import vitapmate.ui.system.DesignConfig

fun viewController(): UIViewController {
    startIosApp()
    return ComposeUIViewController {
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
            fontRes = IosHostAppActions.appFontRes,
            designConfig = designConfig,
            registry = appThemeRegistry,
        ) {
            val own = LocalDensity.current
            val density = remember(own, s.displaySize) {
                if (s.displaySize == 0) own else Density(own.density * s.displaySize / 100f, own.fontScale)
            }
            CompositionLocalProvider(
                LocalHostAppActions provides IosHostAppActions,
                LocalOpenRequest provides openRequest,
                LocalDensity provides density,
            ) {
                App()
                MessImportHost { openRequest.screen = messFeature.id }
                CookieConsentDialog()
                RegnoSheet()
                HandoverSheet()
            }
        }
    }
}
