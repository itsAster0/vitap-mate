package vitapmate.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance

private const val MIN_CONTRAST = 4.5f

fun contrastRatio(a: Color, b: Color): Float {
    val l1 = maxOf(a.luminance(), b.luminance())
    val l2 = minOf(a.luminance(), b.luminance())
    return (l1 + 0.05f) / (l2 + 0.05f)
}

/**
 * Returns [preferred] if its contrast against [fill] is at least 4.5, otherwise pure black or
 * white — whichever gives stronger contrast.
 */
fun readableOn(fill: Color, preferred: Color): Color {
    if (contrastRatio(fill, preferred) >= MIN_CONTRAST) return preferred
    return if (contrastRatio(fill, Color.Black) >= contrastRatio(fill, Color.White)) Color.Black else Color.White
}
