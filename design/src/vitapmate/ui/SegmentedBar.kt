package vitapmate.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.*
import androidx.compose.ui.unit.*

/**
 * [spans] side by side on a thick track of [length], each solid for its own fill, as a course's
 * weights. They are drawn end to end: only how long each is counts, not where it starts. Longer
 * than the track, they share all of it.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SegmentedBar(spans: List<TrackSpan>, length: Float, modifier: Modifier = Modifier, thickness: Dp = 12.dp) {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { shown = true }
    val grow = animateFloatAsState(if (shown) 1f else 0f, MaterialTheme.motionScheme.slowSpatialSpec())
    val rest = MaterialTheme.colorScheme.surfaceContainerHighest
    val r = AppTheme.shapes.cornerRadius(1.dp)
    Canvas(modifier.fillMaxWidth().height(thickness).clip(AppTheme.shapes.pill)) {
        val factor = grow.value
        val gap = 2.dp.toPx()
        val total = maxOf(length, spans.sumOf { (it.to - it.from).toDouble() }.toFloat())
        val room = size.width - gap * spans.size
        var x = 0f
        val radius = CornerRadius(r.toPx())
        spans.forEach { span ->
            val w = room * (span.to - span.from) / total
            drawRoundRect(span.tone.base.copy(alpha = 0.25f), Offset(x, 0f), Size(w, size.height), radius)
            // The spring overshoots a little; never past the segment.
            drawRoundRect(span.tone.base, Offset(x, 0f), Size((w * span.fill * factor).coerceIn(0f, w), size.height), radius)
            x += w + gap
        }
        if (x < size.width) drawRoundRect(rest, Offset(x, 0f), Size(size.width - x, size.height), radius)
    }
}
