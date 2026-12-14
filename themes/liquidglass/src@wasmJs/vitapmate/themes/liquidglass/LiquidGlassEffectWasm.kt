package vitapmate.themes.liquidglass

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TileMode

// shortcut: frosted blur of the live backdrop with the Canvas tint and Fresnel rim (Android 12's
// look); port the AGSL lens to a Skia RuntimeEffect when the web needs the refraction too.
internal actual fun supportsLiveGlassBackdrop(): Boolean = true

@Composable
internal actual fun rememberPlatformGlassEffect(
    enabled: Boolean,
    width: Float,
    height: Float,
    cornerRadiusPx: Float,
    blurRadiusPx: Float,
    refraction: Float,
    dispersion: Float,
    lensBoost: Float,
    rimStrength: Float,
    tintColor: Color,
    tintAlpha: Float,
    dark: Boolean,
): PlatformGlassEffect {
    val blur = blurRadiusPx.takeIf { enabled && it.isFinite() && it >= 0.5f }
    return remember(blur) {
        PlatformGlassEffect(
            renderEffect = blur?.let { BlurEffect(it, it, TileMode.Clamp) },
            ownsBaseFillAndRim = false,
        )
    }
}
