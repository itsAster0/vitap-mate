package vitapmate.features.grades

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.EaseOutBack
import androidx.compose.animation.core.EaseOutQuint
import androidx.compose.animation.core.tween
import androidx.compose.ui.graphics.PathMeasure
import vitapmate.ui.Motion
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppTheme
import vitapmate.ui.nums

/**
 * Session GPAs as a line over a soft fill, a dot and value per session (the latest larger), and the
 * session under each. The first time it shows after launch the line draws itself left to right,
 * each dot popping in as the line reaches it, the fill following and a ring going out from the
 * latest; after that it's simply there.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun GpaTrend(points: List<Pair<String, Double>>, modifier: Modifier = Modifier) {
    val accent = AppTheme.tones.accent
    // Rings the dots in the block's fill.
    val hole = AppTheme.tones.accentTone.subtle
    val valueStyle = MaterialTheme.typography.labelMedium.nums(fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.onSurface)
    val measurer: TextMeasurer = rememberTextMeasurer()
    val play = remember { !trendDrawn }
    val draw = remember { Animatable(if (play) 0f else 1f) }
    val halo = remember { Animatable(if (play) 0f else 1f) }
    LaunchedEffect(Unit) {
        if (!play) return@LaunchedEffect
        trendDrawn = true
        draw.animateTo(1f, tween(Motion.DRAW, easing = EaseOutQuint))
        halo.animateTo(1f, tween(Motion.LINGER, easing = EaseOutQuint))
    }
    val lo = (points.minOf { it.second } - 0.5).coerceIn(0.0, 10.0)
    val hi = (points.maxOf { it.second } + 0.3).coerceIn(0.0, 10.0)
    Column(
        modifier.fillMaxWidth().testTag("grades.trend").semantics {
            contentDescription = points.joinToString(", ") { "${it.first} ${it.second.fixed2()}" }
        },
    ) {
        Canvas(Modifier.fillMaxWidth().height(96.dp)) {
            val top = 30.dp.toPx()
            val chart = size.height - top - 8.dp.toPx()
            val step = size.width / points.size
            val at = points.mapIndexed { i, (_, gpa) -> Offset(step * (i + 0.5f), top + chart * (1 - ((gpa - lo) / (hi - lo)).toFloat())) }
            val span = (at.last().x - at.first().x).coerceAtLeast(1f)
            // Each dot pops as the line reaches it; the last one as the line ends.
            fun popped(p: Offset) = ((draw.value - (p.x - at.first().x) / span * (1 - DOT_LEAD)) / DOT_LEAD).coerceIn(0f, 1f)
            fun Path.through() = at.forEachIndexed { i, p -> if (i == 0) moveTo(p.x, p.y) else lineTo(p.x, p.y) }
            val line = Path().apply { through() }
            // The fill runs from the line down to the chart's floor.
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
                drawCircle(hole, r + 1.5.dp.toPx(), p)
                drawCircle(accent, r, p)
                val label = measurer.measure(points[i].second.fixed2(), valueStyle)
                drawText(label, topLeft = Offset(p.x - label.size.width / 2f, p.y - r - 6.dp.toPx() - label.size.height), alpha = shown)
            }
        }
        Row(Modifier.fillMaxWidth()) {
            points.forEach { (session, _) ->
                Text(session, Modifier.weight(1f), style = MaterialTheme.typography.labelSmall, color = AppTheme.tones.accentTone.onSubtle, textAlign = TextAlign.Center, maxLines = 1)
            }
        }
    }
}

/** Whether the trend already drew itself since launch. */
private var trendDrawn = false

/** The stretch of the line over which each dot pops in. */
private const val DOT_LEAD = 0.15f
