package vitapmate.features.calendar

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import vitapmate.core.CalendarMark
import vitapmate.ui.AppTheme
import vitapmate.ui.Dot
import vitapmate.ui.Space

private val SHOWN = listOf(CalendarMark.HOLIDAY, CalendarMark.EXAM, CalendarMark.LAB_FAT, CalendarMark.NO_CLASSES, CalendarMark.SPECIAL)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Legend(modifier: Modifier = Modifier) {
    FlowRow(
        modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(Space.md, Alignment.CenterHorizontally),
        verticalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        SHOWN.forEach { mark ->
            val tone = markTone(mark) ?: return@forEach
            val pill = AppTheme.shapes.pill
            Row(
                Modifier.background(if (hollow(mark)) Color.Transparent else tone.subtle, pill)
                    .then(if (hollow(mark)) Modifier.border(1.dp, tone.base, pill) else Modifier)
                    .padding(horizontal = 10.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                Dot(size = 7.dp, color = if (hollow(mark)) Color.Transparent else tone.base, ring = if (hollow(mark)) tone.base else null)
                Text(markLabel(mark), style = MaterialTheme.typography.labelMedium, color = tone.onSubtle)
            }
        }
    }
}
