package vitapmate.features.grades

import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import vitapmate.ui.AppTheme
import vitapmate.ui.ChartEntry
import vitapmate.ui.LineChart

@Composable
internal fun GpaTrend(points: List<Pair<String, Double>>, modifier: Modifier = Modifier) {
    val play = remember { !trendDrawn }
    LaunchedEffect(Unit) { trendDrawn = true }
    val tone = AppTheme.tones.accentTone
    LineChart(
        points.map { (session, gpa) -> ChartEntry(session, gpa) },
        Double::fixed2,
        modifier.testTag("grades.trend"),
        min = (points.minOf { it.second } - 0.5).coerceIn(0.0, 10.0),
        max = (points.maxOf { it.second } + 0.3).coerceIn(0.0, 10.0),
        animate = play,
        background = tone.subtle,
        labelColor = tone.onSubtle,
    )
}

private var trendDrawn = false
