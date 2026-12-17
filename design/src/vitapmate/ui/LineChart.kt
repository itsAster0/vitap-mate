package vitapmate.ui

import androidx.compose.animation.core.*
import androidx.compose.ui.graphics.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/**
 * [points] along one line that draws itself in, each with its value ([format]) above and its label
 * below. [min] and [max] are the axis's ends; without them it fits the points. [background] is what
 * it sits on, for the ring around each dot. [description] is read out in place of the values.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun LineChart(
    points: List<ChartEntry>,
    format: (Double) -> String,
    modifier: Modifier = Modifier,
    min: Double? = null,
    max: Double? = null,
    animate: Boolean = true,
    background: Color = AppTheme.colors.card,
    labelColor: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    description: String? = null,
) {
    if (points.isEmpty()) return
    val accent = AppTheme.tones.accent
    val valueStyle = MaterialTheme.typography.labelMedium.nums(fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.onSurface)
    val measurer: TextMeasurer = rememberTextMeasurer()
    val play = remember { animate }
    val draw = remember { Animatable(if (play) 0f else 1f) }
    val halo = remember { Animatable(if (play) 0f else 1f) }
    LaunchedEffect(Unit) {
        if (!play) return@LaunchedEffect
        draw.animateTo(1f, tween(Motion.DRAW, easing = EaseOutQuint))
        halo.animateTo(1f, tween(Motion.LINGER, easing = EaseOutQuint))
    }
    val lo = min ?: points.minOf { it.value }
    val range = (max ?: points.maxOf { it.value }) - lo
    Column(
        modifier.fillMaxWidth().semantics {
            contentDescription = description ?: points.joinToString(", ") { "${it.label} ${format(it.value)}" }
        },
    ) {
        Canvas(Modifier.fillMaxWidth().height(96.dp)) {
            val top = 30.dp.toPx()
            val chart = size.height - top - 8.dp.toPx()
            val step = size.width / points.size
            val at = points.mapIndexed { i, (_, value) ->
                // Values that are all the same lie along the middle.
                val up = if (range > 0) ((value - lo) / range).toFloat() else 0.5f
                Offset(step * (i + 0.5f), top + chart * (1 - up))
            }
            val span = (at.last().x - at.first().x).coerceAtLeast(1f)
            fun popped(p: Offset) = ((draw.value - (p.x - at.first().x) / span * (1 - DOT_LEAD)) / DOT_LEAD).coerceIn(0f, 1f)
            fun Path.through() = at.forEachIndexed { i, p -> if (i == 0) moveTo(p.x, p.y) else lineTo(p.x, p.y) }
            val line = Path().apply { through() }
            val area = Path().apply {
                through()
                lineTo(at.last().x, size.height)
                lineTo(at.first().x, size.height)
                close()
            }
            drawPath(area, accent.copy(alpha = 0.12f * ((draw.value - 0.5f) / 0.5f).coerceIn(0f, 1f)))
            val drawn = if (draw.value >= 1f) line else Path().also { out ->
                val measure = PathMeasure().apply { setPath(line, false) }
                measure.getSegment(0f, measure.length * draw.value, out, true)
            }
            drawPath(drawn, accent, style = Stroke(3.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
            at.forEachIndexed { i, p ->
                val shown = popped(p)
                if (shown <= 0f) return@forEachIndexed
                val r = (if (i == at.lastIndex) 7 else 5).dp.toPx() * EaseOutBack.transform(shown)
                if (i == at.lastIndex && halo.value in 0.001f..0.999f) {
                    drawCircle(accent.copy(alpha = 0.5f * (1 - halo.value)), r * (1 + 2 * halo.value), p, style = Stroke(2.dp.toPx()))
                }
                drawCircle(background, r + 1.5.dp.toPx(), p)
                drawCircle(accent, r, p)
                val label = measurer.measure(format(points[i].value), valueStyle)
                drawText(label, topLeft = Offset(p.x - label.size.width / 2f, p.y - r - 6.dp.toPx() - label.size.height), alpha = shown)
            }
        }
        Row(Modifier.fillMaxWidth()) {
            points.forEach { (label) ->
                Text(label, Modifier.weight(1f), style = MaterialTheme.typography.labelSmall, color = labelColor, textAlign = TextAlign.Center, maxLines = 1)
            }
        }
    }
}

private const val DOT_LEAD = 0.15f
