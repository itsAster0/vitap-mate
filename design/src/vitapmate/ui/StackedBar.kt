package vitapmate.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.unit.dp

/**
 * [points] as shares of one bar, each in its own tone with its label inside where it fits.
 * [description] is read out, when given.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun StackedBar(points: List<ChartEntry>, modifier: Modifier = Modifier, description: String? = null) {
    val total = points.sumOf { it.value }.toFloat()
    if (total <= 0f) return
    val fallback = neutralTone
    val letter = MaterialTheme.typography.labelLargeEmphasized.copy(color = AppTheme.colors.background)
    val measurer = rememberTextMeasurer()
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { shown = true }
    val grow by animateFloatAsState(if (shown) 1f else 0f, MaterialTheme.motionScheme.slowSpatialSpec())
    val outerDp = AppTheme.shapes.cornerRadius(15.dp)
    val innerDp = AppTheme.shapes.cornerRadius(9.dp)
    Canvas(modifier.fillMaxWidth().height(30.dp).then(if (description == null) Modifier else Modifier.semantics { contentDescription = description })) {
        val gap = 3.dp.toPx()
        val outer = CornerRadius(outerDp.toPx())
        val inner = CornerRadius(innerDp.toPx())
        val room = (size.width - gap * (points.size - 1)) * grow.coerceIn(0f, 1f)
        var x = 0f
        points.forEachIndexed { i, (label, value, tone) ->
            val w = room * value.toFloat() / total
            val start = if (i == 0) outer else inner
            val end = if (i == points.lastIndex) outer else inner
            drawPath(Path().apply { addRoundRect(RoundRect(x, 0f, x + w, size.height, start, end, end, start)) }, (tone ?: fallback).base)
            val text = measurer.measure(label, letter)
            if (text.size.width + 8.dp.toPx() <= w) {
                drawText(text, topLeft = Offset(x + (w - text.size.width) / 2f, (size.height - text.size.height) / 2f))
            }
            x += w + gap
        }
    }
}
