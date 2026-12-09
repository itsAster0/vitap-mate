package vitapmate.features.settings

import androidx.compose.ui.graphics.Color

/**
 * The launcher icons (Settings → Appearance → App icon): the mascot on a flat colour.
 * On Android each is an `activity-alias` (`vitapmate.Icon<name>`); see `SettingsAndroid.kt`.
 */
enum class AppIcon(val background: Color, val lightHead: Boolean) {
    Yellow(Color(0xFFFFD60A), false),
    Orange(Color(0xFFFF5A1F), true),
    Green(Color(0xFF00B869), true),
    Blue(Color(0xFF1A73E8), true),
    White(Color(0xFFFFFFFF), false),
}
