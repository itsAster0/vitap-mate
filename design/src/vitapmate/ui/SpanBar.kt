package vitapmate.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.unit.dp

/**
 * [spans] where they lie on a thin track that runs [from]..[to], as a day's classes. With [now],
 * a mark stands there and each span is solid only up to it.
 */
@Composable
fun SpanBar(spans: List<TrackSpan>, from: Float, to: Float, modifier: Modifier = Modifier, now: Float? = null) {
    val scheme = MaterialTheme.colorScheme
    val length = (to - from).takeIf { it > 0f } ?: 1f
    Canvas(modifier.fillMaxWidth().height(12.dp)) {
        fun x(at: Float) = ((at - from) / length).coerceIn(0f, 1f) * size.width
        val h = 6.dp.toPx()
        val top = (size.height - h) / 2
        val r = CornerRadius(h / 2)
        drawRoundRect(scheme.surfaceContainerHighest, Offset(0f, top + h / 2 - 1.dp.toPx()), Size(size.width, 2.dp.toPx()), CornerRadius(1.dp.toPx()))
        for (span in spans) {
            val tone = span.tone
            val left = x(span.from) + 1.dp.toPx()
            val width = maxOf(h, x(span.to) - x(span.from) - 2.dp.toPx())
            drawRoundRect(if (now == null) tone.base else tone.subtle, Offset(left, top), Size(width, h), r)
            if (now != null && now > span.from) {
                val done = ((now - span.from) / (span.to - span.from)).coerceIn(0f, 1f)
                clipRect(right = left + width * done) { drawRoundRect(tone.base, Offset(left, top), Size(width, h), r) }
            }
        }
        if (now != null && now in from..to) {
            drawRoundRect(scheme.onSurface, Offset(x(now) - 1.5.dp.toPx(), 0f), Size(3.dp.toPx(), size.height), CornerRadius(1.5.dp.toPx()))
        }
    }
}
