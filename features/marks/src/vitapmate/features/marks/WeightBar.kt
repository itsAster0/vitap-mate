package vitapmate.features.marks

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.*
import androidx.compose.ui.unit.*
import vitapmate.core.MarksCourse
import vitapmate.core.ScoreBand
import vitapmate.ui.AppTheme
import vitapmate.ui.tone

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun WeightBar(course: MarksCourse, modifier: Modifier = Modifier, thickness: Dp = 12.dp) {
    val parts = course.assessments.mapNotNull { a ->
        val weight = a.weightage ?: return@mapNotNull null
        if (a.reevaluation || (a.scored == null && a.band != ScoreBand.ABSENT)) return@mapNotNull null
        Triple(weight.toFloat(), ((a.weighted ?: 0.0) / weight).toFloat().coerceIn(0f, 1f), a.band.tone())
    }
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { shown = true }
    val grow = animateFloatAsState(if (shown) 1f else 0f, MaterialTheme.motionScheme.slowSpatialSpec())
    val rest = MaterialTheme.colorScheme.surfaceContainerHighest
    val r = AppTheme.shapes.cornerRadius(1.dp)
    Canvas(modifier.fillMaxWidth().height(thickness).clip(AppTheme.shapes.pill)) {
        val factor = grow.value
        val gap = 2.dp.toPx()
        val total = maxOf(100f, parts.sumOf { it.first.toDouble() }.toFloat())
        val room = size.width - gap * parts.size
        var x = 0f
        val radius = CornerRadius(r.toPx())
        parts.forEach { (weight, fill, tone) ->
            val w = room * weight / total
            drawRoundRect(tone.base.copy(alpha = 0.25f), Offset(x, 0f), Size(w, size.height), radius)
            // The spring overshoots a little; never past the segment.
            drawRoundRect(tone.base, Offset(x, 0f), Size((w * fill * factor).coerceIn(0f, w), size.height), radius)
            x += w + gap
        }
        if (x < size.width) drawRoundRect(rest, Offset(x, 0f), Size(size.width - x, size.height), radius)
    }
}
