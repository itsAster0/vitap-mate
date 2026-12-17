package vitapmate.ui

import androidx.compose.animation.core.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/**
 * [points] as bars side by side that grow in, each in its own tone with its value ([format]) above
 * where it fits and its label below. [min] and [max] are the axis's ends; without them it runs from
 * zero, so a bar twice as tall is twice as much. [description] is read out in place of the values.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun BarChart(
    points: List<ChartEntry>,
    format: (Double) -> String,
    modifier: Modifier = Modifier,
    min: Double? = null,
    max: Double? = null,
    animate: Boolean = true,
    labelColor: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    description: String? = null,
) {
    if (points.isEmpty()) return
    val fallback = AppTheme.tones.accentTone
    val valueStyle = MaterialTheme.typography.labelMedium.nums(fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.onSurface)
    val measurer = rememberTextMeasurer()
    val play = remember { animate }
    val grow = remember { Animatable(if (play) 0f else 1f) }
    LaunchedEffect(Unit) { if (play) grow.animateTo(1f, tween(Motion.DRAW, easing = EaseOutQuint)) }
    val topDp = AppTheme.shapes.cornerRadius(10.dp)
    val footDp = AppTheme.shapes.cornerRadius(4.dp)
    Column(
        modifier.fillMaxWidth().semantics {
            contentDescription = description ?: points.joinToString(", ") { "${it.label} ${format(it.value)}" }
        },
    ) {
        Canvas(Modifier.fillMaxWidth().height(96.dp)) {
            val room = size.height - 22.dp.toPx()
            val step = size.width / points.size
            val bar = (step * 0.64f).coerceAtMost(44.dp.toPx())
            points.zip(barHeights(points, min, max)).forEachIndexed { i, (point, share) ->
                // A bar of nothing still shows where it stands.
                val h = (room * share).coerceAtLeast(3.dp.toPx()) * grow.value
                val center = step * (i + 0.5f)
                val top = CornerRadius(minOf(topDp.toPx(), bar / 2, h / 2))
                val foot = CornerRadius(minOf(footDp.toPx(), bar / 2, h / 2))
                val shape = RoundRect(center - bar / 2, size.height - h, center + bar / 2, size.height, top, top, foot, foot)
                drawPath(Path().apply { addRoundRect(shape) }, (point.tone ?: fallback).base)
                val value = measurer.measure(format(point.value), valueStyle, maxLines = 1)
                if (value.size.width <= step) {
                    drawText(value, topLeft = Offset(center - value.size.width / 2f, size.height - h - 4.dp.toPx() - value.size.height), alpha = grow.value)
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = Space.xs)) {
            points.forEach { (label) ->
                Text(label, Modifier.weight(1f), style = MaterialTheme.typography.labelSmall, color = labelColor, textAlign = TextAlign.Center, maxLines = 1)
            }
        }
    }
}

/** How much of the axis each of [points] fills, 0 to 1. Without [min] the axis holds zero. */
internal fun barHeights(points: List<ChartEntry>, min: Double?, max: Double?): List<Float> {
    val lo = min ?: minOf(0.0, points.minOf { it.value })
    val range = (max ?: maxOf(lo, points.maxOf { it.value })) - lo
    return points.map { if (range > 0) ((it.value - lo) / range).toFloat().coerceIn(0f, 1f) else 0f }
}
