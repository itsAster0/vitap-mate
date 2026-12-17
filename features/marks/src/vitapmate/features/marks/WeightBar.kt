package vitapmate.features.marks

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import vitapmate.core.MarksCourse
import vitapmate.core.ScoreBand
import vitapmate.ui.SegmentedBar
import vitapmate.ui.TrackSpan
import vitapmate.ui.tone

@Composable
internal fun WeightBar(course: MarksCourse, modifier: Modifier = Modifier) {
    val spans = course.assessments.mapNotNull { a ->
        val weight = a.weightage ?: return@mapNotNull null
        if (a.reevaluation || (a.scored == null && a.band != ScoreBand.ABSENT)) return@mapNotNull null
        TrackSpan(0f, weight.toFloat(), a.band.tone(), ((a.weighted ?: 0.0) / weight).toFloat().coerceIn(0f, 1f))
    }
    SegmentedBar(spans, length = 100f, modifier)
}
