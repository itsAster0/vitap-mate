package vitapmate.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.text.font.FontFamily

// Dark mode needs nothing here: Compose's isSystemInDarkTheme() on the web follows
// `prefers-color-scheme` and recomposes when it changes.

@Composable
internal actual fun rememberDynamicWallpaperScheme(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette>? = null

@Composable
actual fun rememberFont(fontRes: Int): FontFamily = FontFamily.Default
