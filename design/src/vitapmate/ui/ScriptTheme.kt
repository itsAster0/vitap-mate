package vitapmate.ui

import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import kotlin.math.abs
import vitapmate.core.DrawRecipe
import vitapmate.core.ThemeFont
import vitapmate.core.ThemeMotion
import vitapmate.core.ThemeParamSpec
import vitapmate.core.ThemeRecipe
import vitapmate.core.ThemeSeed
import vitapmate.core.ThemeSurfaceRole
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.FONT_MONO
import vitapmate.ui.system.FONT_SANS
import vitapmate.ui.system.FONT_SERIF
import vitapmate.ui.system.MOTION_EXPRESSIVE
import vitapmate.ui.system.MOTION_FLUID
import vitapmate.ui.system.MOTION_GENTLE
import vitapmate.ui.system.MOTION_SNAPPY
import vitapmate.ui.system.seededColorScheme

// seededColorScheme gives every seed at least this much colour; a greyer one is faded after.
private const val MIN_SATURATION = 0.28f

/** A scripted theme as the app draws it: its colours, and what it paints behind surfaces and over the app. */
@Immutable
data class ScriptTheme(
    val scheme: ColorScheme,
    val tones: AppPalette,
    val surfaces: Map<ThemeSurfaceRole, DrawRecipe>,
    val atmosphere: DrawRecipe?,
)

/** Grows the colours of this recipe; without a seed they stay the student's own, [scheme] and [tones]. */
fun ThemeRecipe.toScriptTheme(dark: Boolean, scheme: ColorScheme, tones: AppPalette, pureBlack: Boolean = false): ScriptTheme {
    val (ownScheme, ownTones) = seed?.colors(dark, pureBlack) ?: (scheme to tones)
    val live = accent?.let { it.colors(dark, pureBlack).second.accentTone to it.toColor() }
    return ScriptTheme(
        scheme = ownScheme,
        tones = if (live == null) ownTones else AppPalette.fromSeed(ownScheme, dark, live.first, live.second),
        surfaces = surfaces.associate { it.role to it.recipe },
        atmosphere = atmosphere,
    )
}

/** [config] with this recipe's font, motion and scales, which multiply the student's. */
fun ThemeRecipe.applyTo(config: DesignConfig): DesignConfig = config.copy(
    fontId = when (font) {
        ThemeFont.SANS -> FONT_SANS
        ThemeFont.MONO -> FONT_MONO
        ThemeFont.SERIF -> FONT_SERIF
    },
    motionId = when (motion) {
        ThemeMotion.EXPRESSIVE -> MOTION_EXPRESSIVE
        ThemeMotion.FLUID -> MOTION_FLUID
        ThemeMotion.SNAPPY -> MOTION_SNAPPY
        ThemeMotion.GENTLE -> MOTION_GENTLE
    },
    cornerScale = config.cornerScale * cornerScale.toFloat(),
    borderScale = config.borderScale * borderScale.toFloat(),
    shadowScale = config.shadowScale * shadowScale.toFloat(),
    densityScale = config.densityScale * densityScale.toFloat(),
).normalized()

/** Each slider's value as 0 to 1 of its range, as [DrawRecipeCanvas] takes them. */
fun List<ThemeParamSpec>.fractions(values: Map<String, Double>): Map<String, Float> = associate {
    val span = it.max - it.min
    val value = values[it.key] ?: it.defaultValue
    it.key to if (span > 0) ((value - it.min) / span).toFloat().coerceIn(0f, 1f) else 1f
}

private fun ThemeSeed.colors(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val seed = toColor()
    val own = seededColorScheme(seed, dark, pureBlack)
    val keep = chroma.toFloat() / MIN_SATURATION
    if (keep >= 1f) return own
    val scheme = own.first.faded(keep)
    val accent = own.second.accentTone.run { Tone(base.faded(keep), subtle.faded(keep), onSubtle.faded(keep)) }
    return scheme to AppPalette.fromSeed(scheme, dark, accent, seed)
}

/** The seed as a colour with its CAM16 hue, at [MIN_SATURATION] or more so the hue is there to read. */
internal fun ThemeSeed.toColor(): Color {
    val saturation = chroma.toFloat().coerceIn(MIN_SATURATION, 1f)
    // HSL's hues are not CAM16's, and there is no way back from one but to look.
    return List(360) { Color.hsl(it.toFloat(), saturation, 0.5f) }.minBy {
        val off = abs(cam16Hue(it.toArgb()) - hue).mod(360.0)
        minOf(off, 360 - off)
    }
}

/** [keep] of this colour's colour, as bright as before. */
private fun Color.faded(keep: Float): Color {
    val y = luminance()
    return lerp(Color(y, y, y, alpha, ColorSpaces.LinearSrgb).convert(ColorSpaces.Srgb), this, keep.coerceIn(0f, 1f))
}

/** Everything but the error colours, which have to stay red. */
private fun ColorScheme.faded(keep: Float): ColorScheme = copy(
    primary = primary.faded(keep),
    onPrimary = onPrimary.faded(keep),
    primaryContainer = primaryContainer.faded(keep),
    onPrimaryContainer = onPrimaryContainer.faded(keep),
    inversePrimary = inversePrimary.faded(keep),
    secondary = secondary.faded(keep),
    onSecondary = onSecondary.faded(keep),
    secondaryContainer = secondaryContainer.faded(keep),
    onSecondaryContainer = onSecondaryContainer.faded(keep),
    tertiary = tertiary.faded(keep),
    onTertiary = onTertiary.faded(keep),
    tertiaryContainer = tertiaryContainer.faded(keep),
    onTertiaryContainer = onTertiaryContainer.faded(keep),
    background = background.faded(keep),
    onBackground = onBackground.faded(keep),
    surface = surface.faded(keep),
    onSurface = onSurface.faded(keep),
    surfaceVariant = surfaceVariant.faded(keep),
    onSurfaceVariant = onSurfaceVariant.faded(keep),
    surfaceTint = surfaceTint.faded(keep),
    inverseSurface = inverseSurface.faded(keep),
    inverseOnSurface = inverseOnSurface.faded(keep),
    outline = outline.faded(keep),
    outlineVariant = outlineVariant.faded(keep),
    surfaceBright = surfaceBright.faded(keep),
    surfaceDim = surfaceDim.faded(keep),
    surfaceContainerLowest = surfaceContainerLowest.faded(keep),
    surfaceContainerLow = surfaceContainerLow.faded(keep),
    surfaceContainer = surfaceContainer.faded(keep),
    surfaceContainerHigh = surfaceContainerHigh.faded(keep),
    surfaceContainerHighest = surfaceContainerHighest.faded(keep),
)
