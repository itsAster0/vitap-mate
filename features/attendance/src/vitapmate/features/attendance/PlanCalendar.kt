package vitapmate.features.attendance

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppTheme
import vitapmate.ui.Space
import vitapmate.ui.Tone
import vitapmate.ui.daysInMonth
import vitapmate.ui.firstOfMonth
import vitapmate.ui.formatDay
import vitapmate.ui.isoWeekday
import vitapmate.ui.nums

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun PlanCalendar(
    days: List<Int>,
    tag: String,
    toneOf: (Int) -> Tone?,
    onTap: (Int) -> Unit,
    modifier: Modifier = Modifier,
    shape: Shape = AppTheme.shapes.pill,
    corner: @Composable BoxScope.(day: Int, tone: Tone?) -> Unit = { _, _ -> },
) {
    val scheme = MaterialTheme.colorScheme
    val open = days.toSet()
    Column(modifier, verticalArrangement = Arrangement.spacedBy(Space.md)) {
        for (first in days.map { firstOfMonth(it) }.distinct()) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(formatDay(first, "MMMM"), style = MaterialTheme.typography.labelLarge, color = scheme.onSurfaceVariant)
                Row(Modifier.fillMaxWidth()) {
                    for (d in listOf("M", "T", "W", "T", "F", "S", "S")) {
                        Text(d, Modifier.weight(1f), style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant, textAlign = TextAlign.Center)
                    }
                }
                val leading = isoWeekday(first) - 1
                val length = daysInMonth(first)
                for (week in 0 until (leading + length + 6) / 7) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        for (col in 0 until 7) {
                            val n = week * 7 + col - leading
                            val day = first + n
                            val usable = n in 0 until length && day in open
                            val tone = if (usable) toneOf(day) else null
                            Box(
                                Modifier.weight(1f).height(44.dp)
                                    .then(
                                        when {
                                            tone != null -> Modifier.background(tone.subtle, shape).border(1.5.dp, tone.base, shape)
                                            usable -> Modifier.border(1.dp, scheme.outlineVariant, shape)
                                            else -> Modifier
                                        },
                                    )
                                    .then(if (usable) Modifier.clip(shape).clickable { onTap(day) }.testTag("$tag.$day") else Modifier),
                                Alignment.Center,
                            ) {
                                if (n !in 0 until length) return@Box
                                if (usable) corner(day, tone)
                                Text(
                                    "${n + 1}",
                                    style = MaterialTheme.typography.labelLarge.nums(),
                                    fontWeight = if (usable) FontWeight.Bold else FontWeight.Normal,
                                    color = when {
                                        tone != null -> tone.onSubtle
                                        usable -> scheme.onSurface
                                        else -> scheme.onSurfaceVariant.copy(alpha = 0.4f)
                                    },
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
