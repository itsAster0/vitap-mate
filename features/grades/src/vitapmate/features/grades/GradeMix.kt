package vitapmate.features.grades

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import vitapmate.core.GradeCount
import vitapmate.ui.ChartEntry
import vitapmate.ui.Space
import vitapmate.ui.StackedBar

@Composable
internal fun GradeMix(counts: List<GradeCount>, modifier: Modifier = Modifier) {
    if (counts.isEmpty()) return
    Column(modifier.fillMaxWidth().testTag("grades.mix")) {
        StackedBar(counts.map { ChartEntry(it.grade, it.count.toDouble(), gradeTone(it.grade)) })
        Spacer(Modifier.height(Space.sm))
        GradeLegend(counts)
    }
}
