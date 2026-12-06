package vitapmate.ui.system

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import vitapmate.ui.AppPalette
import vitapmate.ui.Tone
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * Lightweight runtime seed-to-Material3 scheme generator so users and theme packs can supply any
 * custom accent hex (or curated seed colors) without bundling `material-kolor` in the release APK.
 */
fun seededColorScheme(
    seed: Color,
    dark: Boolean,
    pureBlack: Boolean = false,
    secondarySeed: Color? = null,
    tertiarySeed: Color? = null,
    neutralTint: Float = 0.04f,
): Pair<ColorScheme, AppPalette> {
    val hsl = toHsl(seed)
    val secHsl = secondarySeed?.let(::toHsl) ?: floatArrayOf((hsl[0] + 18f) % 360f, (hsl[1] * 0.45f).coerceIn(0.12f, 0.45f), 0.5f)
    val tertHsl = tertiarySeed?.let(::toHsl) ?: floatArrayOf((hsl[0] + 60f) % 360f, (hsl[1] * 0.65f).coerceIn(0.2f, 0.7f), 0.5f)
    val sat = hsl[1].coerceIn(0.28f, 0.92f)
    val nSat = (sat * neutralTint).coerceIn(0f, 0.14f)

    fun pTone(l: Float, s: Float = sat) = fromHsl(hsl[0], s, l)
    fun sTone(l: Float) = fromHsl(secHsl[0], secHsl[1], l)
    fun tTone(l: Float) = fromHsl(tertHsl[0], tertHsl[1], l)
    fun nTone(l: Float) = fromHsl(hsl[0], nSat, l)

    val scheme = if (!dark) {
        val primary = pTone(0.42f)
        val onPrimary = if (primary.luminance() > 0.48f) Color(0xFF141414) else Color.White
        val primaryContainer = pTone(0.90f, (sat * 0.78f).coerceAtMost(0.85f))
        val onPrimaryContainer = pTone(0.16f)
        val secondary = sTone(0.44f)
        val secondaryContainer = sTone(0.90f)
        val tertiary = tTone(0.44f)
        val tertiaryContainer = tTone(0.90f)
        lightColorScheme(
            primary = primary,
            onPrimary = onPrimary,
            primaryContainer = primaryContainer,
            onPrimaryContainer = onPrimaryContainer,
            inversePrimary = pTone(0.76f),
            secondary = secondary,
            onSecondary = Color.White,
            secondaryContainer = secondaryContainer,
            onSecondaryContainer = sTone(0.16f),
            tertiary = tertiary,
            onTertiary = Color.White,
            tertiaryContainer = tertiaryContainer,
            onTertiaryContainer = tTone(0.16f),
            background = nTone(0.985f),
            onBackground = nTone(0.11f),
            surface = nTone(0.985f),
            onSurface = nTone(0.11f),
            surfaceVariant = nTone(0.90f),
            onSurfaceVariant = nTone(0.32f),
            surfaceTint = primary,
            inverseSurface = nTone(0.19f),
            inverseOnSurface = nTone(0.95f),
            error = Color(0xFFBF0715),
            onError = Color.White,
            errorContainer = Color(0xFFFFDAD6),
            onErrorContainer = Color(0xFF410002),
            outline = nTone(0.48f),
            outlineVariant = nTone(0.79f),
            scrim = Color.Black,
            surfaceBright = nTone(0.99f),
            surfaceDim = nTone(0.87f),
            surfaceContainerLowest = Color.White,
            surfaceContainerLow = nTone(0.96f),
            surfaceContainer = nTone(0.94f),
            surfaceContainerHigh = nTone(0.915f),
            surfaceContainerHighest = nTone(0.89f),
        )
    } else {
        val primary = pTone(0.76f, (sat * 0.85f).coerceIn(0.28f, 0.88f))
        val onPrimary = pTone(0.14f)
        val primaryContainer = pTone(0.28f, (sat * 0.72f).coerceIn(0.22f, 0.75f))
        val onPrimaryContainer = pTone(0.92f)
        val secondary = sTone(0.76f)
        val secondaryContainer = sTone(0.26f)
        val tertiary = tTone(0.76f)
        val tertiaryContainer = tTone(0.28f)
        val bg = if (pureBlack) Color.Black else nTone(0.08f)
        val lowest = if (pureBlack) Color.Black else nTone(0.055f)
        val low = if (pureBlack) nTone(0.07f) else nTone(0.115f)
        val mid = if (pureBlack) nTone(0.10f) else nTone(0.14f)
        val high = if (pureBlack) nTone(0.14f) else nTone(0.175f)
        val highest = if (pureBlack) nTone(0.19f) else nTone(0.22f)
        darkColorScheme(
            primary = primary,
            onPrimary = onPrimary,
            primaryContainer = primaryContainer,
            onPrimaryContainer = onPrimaryContainer,
            inversePrimary = pTone(0.42f),
            secondary = secondary,
            onSecondary = sTone(0.15f),
            secondaryContainer = secondaryContainer,
            onSecondaryContainer = sTone(0.90f),
            tertiary = tertiary,
            onTertiary = tTone(0.15f),
            tertiaryContainer = tertiaryContainer,
            onTertiaryContainer = tTone(0.90f),
            background = bg,
            onBackground = nTone(0.91f),
            surface = bg,
            onSurface = nTone(0.91f),
            surfaceVariant = nTone(0.28f),
            onSurfaceVariant = nTone(0.75f),
            surfaceTint = primary,
            inverseSurface = nTone(0.90f),
            inverseOnSurface = nTone(0.19f),
            error = Color(0xFFFFB4AB),
            onError = Color(0xFF690005),
            errorContainer = Color(0xFF93000A),
            onErrorContainer = Color(0xFFFFDAD6),
            outline = nTone(0.56f),
            outlineVariant = nTone(0.29f),
            scrim = Color.Black,
            surfaceBright = nTone(0.24f),
            surfaceDim = bg,
            surfaceContainerLowest = lowest,
            surfaceContainerLow = low,
            surfaceContainer = mid,
            surfaceContainerHigh = high,
            surfaceContainerHighest = highest,
        )
    }

    val accentTone = if (!dark) {
        Tone(
            base = scheme.primary,
            subtle = lerp(scheme.primaryContainer, Color.White, 0.35f),
            onSubtle = scheme.onPrimaryContainer,
        )
    } else {
        Tone(
            base = scheme.primary,
            subtle = lerp(scheme.primaryContainer, scheme.surface, 0.3f),
            onSubtle = scheme.onPrimaryContainer,
        )
    }
    return scheme to AppPalette.fromSeed(scheme, dark, accentTone, seed)
}

private fun toHsl(c: Color): FloatArray {
    val r = c.red
    val g = c.green
    val b = c.blue
    val hi = max(r, max(g, b))
    val lo = min(r, min(g, b))
    val d = hi - lo
    val l = (hi + lo) * 0.5f
    val s = if (d < 1e-5f) 0f else d / (1f - abs(2f * l - 1f))
    val h = when {
        d < 1e-5f -> 0f
        hi == r -> 60f * (((g - b) / d) % 6f)
        hi == g -> 60f * (((b - r) / d) + 2f)
        else -> 60f * (((r - g) / d) + 4f)
    }
    return floatArrayOf((h + 360f) % 360f, s.coerceIn(0f, 1f), l.coerceIn(0f, 1f))
}

private fun fromHsl(h: Float, s: Float, l: Float): Color {
    val c = (1f - abs(2f * l - 1f)) * s
    val x = c * (1f - abs(((h / 60f) % 2f) - 1f))
    val m = l - c * 0.5f
    val (r, g, b) = when {
        h < 60f -> Triple(c, x, 0f)
        h < 120f -> Triple(x, c, 0f)
        h < 180f -> Triple(0f, c, x)
        h < 240f -> Triple(0f, x, c)
        h < 300f -> Triple(x, 0f, c)
        else -> Triple(c, 0f, x)
    }
    return Color((r + m).coerceIn(0f, 1f), (g + m).coerceIn(0f, 1f), (b + m).coerceIn(0f, 1f), 1f)
}
