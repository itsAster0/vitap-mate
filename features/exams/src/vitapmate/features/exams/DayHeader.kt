package vitapmate.features.exams

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppTheme
import vitapmate.ui.StatusChip
import vitapmate.ui.Space
import vitapmate.ui.Tone
import vitapmate.ui.formatDay
import vitapmate.ui.nums

/** "MON 10 AUG", how far off (Today in danger, Tomorrow in warning, In 3 days in the accent), and the day's count. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun DayHeader(day: Int, today: Int, count: Int, modifier: Modifier = Modifier) {
    val tones = AppTheme.tones
    val scheme = MaterialTheme.colorScheme
    val (label, tone) = when (val days = day - today) {
        0 -> "Today" to tones.danger
        1 -> "Tomorrow" to tones.warning
        else -> "In $days days" to tones.accentTone
    }
    Row(
        modifier.fillMaxWidth().padding(start = 2.dp, top = Space.md, end = 2.dp, bottom = Space.xs).testTag("exams.day.$day"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        DateBlock(day, tone)
        Spacer(Modifier.width(Space.md))
        Text(formatDay(day, "EEE d MMM").uppercase(), style = MaterialTheme.typography.titleSmallEmphasized.nums())
        Spacer(Modifier.width(Space.sm))
        StatusChip(label, tone)
        Spacer(Modifier.weight(1f))
        if (count > 1) Text("$count exams", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
    }
}

/** The weekday over the day number in [tone]'s fill (a day header, a written paper). */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun DateBlock(day: Int, tone: Tone, modifier: Modifier = Modifier) {
    Column(
        modifier.widthIn(min = 46.dp).heightIn(min = 50.dp).background(tone.subtle, MaterialTheme.shapes.large).padding(horizontal = 6.dp, vertical = 4.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(formatDay(day, "EEE").uppercase(), style = MaterialTheme.typography.labelSmall, color = tone.onSubtle)
        Text(formatDay(day, "d"), style = MaterialTheme.typography.titleMediumEmphasized.nums(), color = tone.onSubtle)
    }
}
