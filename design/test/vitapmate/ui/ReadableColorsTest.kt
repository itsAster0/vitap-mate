package vitapmate.ui

import androidx.compose.ui.graphics.Color
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import vitapmate.ui.system.seededColorScheme

class ReadableColorsTest {
    @Test
    fun seededPrimaryAndContainerPairsReachMinContrastAcrossHues() {
        for (dark in listOf(false, true)) {
            for (hue in 0..345 step 15) {
                val seed = hslColor(hue.toFloat(), 0.72f, 0.50f)
                val (scheme, _) = seededColorScheme(seed, dark = dark)
                val onPrimary = readableOn(scheme.primary, scheme.onPrimary)
                val primaryContrast = contrastRatio(scheme.primary, onPrimary)
                assertTrue(
                    primaryContrast >= 4.5f,
                    "dark=$dark hue=$hue primary contrast was $primaryContrast",
                )
                val containerContrast = contrastRatio(scheme.primaryContainer, scheme.onPrimaryContainer)
                assertTrue(
                    containerContrast >= 4.5f,
                    "dark=$dark hue=$hue container contrast was $containerContrast",
                )
            }
        }
    }

    @Test
    fun readableOnKeepsPreferredWhenContrastPassesAndFallsBackOtherwise() {
        val preferred = Color(0xFFE0E8F0)
        assertEquals(preferred, readableOn(Color(0xFF102030), preferred))
        assertEquals(Color.Black, readableOn(Color.White, Color(0xFFCCCCCC)))
        assertEquals(Color.White, readableOn(Color.Black, Color(0xFF222222)))
    }
}

private fun hslColor(h: Float, s: Float, l: Float): Color {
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
