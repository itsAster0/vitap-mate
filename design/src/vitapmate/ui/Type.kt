package vitapmate.ui

import androidx.compose.material3.Typography
import androidx.compose.runtime.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.unit.*
import kotlin.math.exp

/**
 * Google Sans Flex (variable, Latin subset with opsz 14, wdth 100 and ROND 0 pinned), one face per
 * used weight. Loaded via Android's resource Font API so AssetManager mmaps the TTF once instead
 * of copying 5 × 205 KB into Java DirectByteBuffers.
 */
private var cachedFontRes: Int = 0
private var cachedFontFamily: FontFamily = FontFamily.Default

@Composable
fun rememberFont(fontRes: Int = 0): FontFamily {
    if (fontRes == 0) return FontFamily.Default
    if (cachedFontRes != fontRes) {
        cachedFontRes = fontRes
        cachedFontFamily = FontFamily(
            Font(fontRes, FontWeight.Normal, variationSettings = FontVariation.Settings(FontVariation.weight(400))),
            Font(fontRes, FontWeight.Medium, variationSettings = FontVariation.Settings(FontVariation.weight(500))),
            Font(fontRes, FontWeight.SemiBold, variationSettings = FontVariation.Settings(FontVariation.weight(600))),
            Font(fontRes, FontWeight.Bold, variationSettings = FontVariation.Settings(FontVariation.weight(700))),
            Font(fontRes, FontWeight.ExtraBold, variationSettings = FontVariation.Settings(FontVariation.weight(800))),
        )
    }
    return cachedFontFamily
}

/**
 * The app font at [size] sp with Inter's "dynamic metrics" tracking, so headings sit tight and
 * captions keep a little air; [height] is a multiple of the size, centred.
 * shortcut: the tracking curve is Inter's, not retuned for Google Sans Flex; retune if small labels look cramped.
 */
private fun tracked(size: Float, height: Float, family: FontFamily, weight: FontWeight? = null): TextStyle {
    val em = -0.0223f + 0.185f * exp(-0.1745f * size)
    return TextStyle(
        fontFamily = family,
        fontSize = size.sp,
        fontWeight = weight,
        lineHeight = height.em,
        letterSpacing = (em * size).sp,
        lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
    )
}

internal fun appTypography(f: FontFamily): Typography {
    fun t(size: Float, height: Float, weight: Int) = tracked(size, height, f, FontWeight(weight))
    return Typography(
        displayLarge = t(48f, 1.15f, 600), displayMedium = t(36f, 1.2f, 600), displaySmall = t(30f, 1.2f, 600),
        headlineLarge = t(30f, 1.25f, 600), headlineMedium = t(26f, 1.25f, 600), headlineSmall = t(22f, 1.3f, 600),
        titleLarge = t(20f, 1.35f, 600), titleMedium = t(18f, 1.4f, 500), titleSmall = t(16f, 1.4f, 500),
        bodyLarge = t(16f, 1.5f, 400), bodyMedium = t(14f, 1.45f, 400), bodySmall = t(12f, 1.35f, 400),
        labelLarge = t(14f, 1.4f, 500), labelMedium = t(12f, 1.35f, 500), labelSmall = t(11f, 1.3f, 500),
        displayLargeEmphasized = t(48f, 1.15f, 800), displayMediumEmphasized = t(36f, 1.2f, 800),
        displaySmallEmphasized = t(30f, 1.2f, 800), headlineLargeEmphasized = t(30f, 1.25f, 700),
        headlineMediumEmphasized = t(26f, 1.25f, 700), headlineSmallEmphasized = t(22f, 1.3f, 700),
        titleLargeEmphasized = t(20f, 1.35f, 700), titleMediumEmphasized = t(18f, 1.4f, 700),
        titleSmallEmphasized = t(16f, 1.4f, 600), bodyLargeEmphasized = t(16f, 1.5f, 600),
        bodyMediumEmphasized = t(14f, 1.45f, 600), bodySmallEmphasized = t(12f, 1.35f, 600),
        labelLargeEmphasized = t(14f, 1.4f, 700), labelMediumEmphasized = t(12f, 1.35f, 700),
        labelSmallEmphasized = t(11f, 1.3f, 700),
    )
}

@Immutable
class AppType(private val family: FontFamily = FontFamily.Default) {
    val xs: TextStyle = tracked(14f, 1.25f, family)
    val sm: TextStyle = tracked(16f, 1.5f, family)
    val md: TextStyle = tracked(18f, 1.75f, family)
    val lg: TextStyle = tracked(20f, 1.75f, family)
    val xl: TextStyle = tracked(22f, 2f, family)
}

val Typography.labelMediumSemiBold: TextStyle get() = labelMedium.copy(fontWeight = FontWeight.SemiBold)

val Typography.labelSmallSemiBold: TextStyle get() = labelSmall.copy(fontWeight = FontWeight.SemiBold)
