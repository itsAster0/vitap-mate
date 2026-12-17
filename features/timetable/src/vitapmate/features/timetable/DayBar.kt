package vitapmate.features.timetable

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import vitapmate.core.ClassKind
import vitapmate.core.ClassSlot
import vitapmate.ui.AppTheme
import vitapmate.ui.SpanBar
import vitapmate.ui.TrackSpan

@Composable
fun DayBar(slots: List<ClassSlot>, minuteNow: Int?, modifier: Modifier = Modifier, span: Pair<Int, Int>? = null) {
    val tones = AppTheme.tones
    SpanBar(
        slots.map { TrackSpan(it.start.toFloat(), it.end.toFloat(), if (it.kind == ClassKind.LAB) tones.lab else tones.accentTone) },
        from = (span?.first ?: slots.minOf { it.start }).toFloat(),
        to = (span?.second ?: slots.maxOf { it.end }).toFloat(),
        modifier,
        now = minuteNow?.toFloat(),
    )
}
