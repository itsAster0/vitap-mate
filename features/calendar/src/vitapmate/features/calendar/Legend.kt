package vitapmate.features.calendar

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import vitapmate.domain.CalendarMark
import vitapmate.ui.Dot
import vitapmate.ui.Space

private val SHOWN = listOf(CalendarMark.HOLIDAY, CalendarMark.EXAM, CalendarMark.LAB_FAT, CalendarMark.NO_CLASSES, CalendarMark.SPECIAL)

/** What each band colour on the grid means: a chip per mark in its tone, outlined only for days off. */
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
            // A chip in the mark's tone; days off hollow, outlined.
            Row(
                Modifier.background(if (hollow(mark)) Color.Transparent else tone.subtle, CircleShape)
                    .then(if (hollow(mark)) Modifier.border(1.dp, tone.base, CircleShape) else Modifier)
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
