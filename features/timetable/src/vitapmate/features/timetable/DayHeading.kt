package vitapmate.features.timetable

import androidx.compose.animation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.FlaskConical
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Undo2
import vitapmate.core.DayClass
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ButtonVariant
import vitapmate.ui.StatusChip
import vitapmate.ui.clock
import vitapmate.ui.formatDay
import vitapmate.ui.nums

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun DayHeading(day: Int, isToday: Boolean, slots: List<DayClass>, note: String?, isLabFat: Boolean, onToday: () -> Unit, h24: Boolean) {
    val summary = listOfNotNull(
        formatDay(day, "d MMMM"),
        if (slots.isEmpty()) null else "${clock(slots.minOf { it.slot.start }, h24)} – ${clock(slots.maxOf { it.slot.end }, h24)}",
    ).joinToString("  ·  ")
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (isToday) "Today" else formatDay(day, "EEEE"),
                    style = MaterialTheme.typography.displaySmallEmphasized,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (note != null) {
                    Spacer(Modifier.width(8.dp))
                    StatusChip(
                        note,
                        if (isLabFat) AppTheme.tones.warning else AppTheme.tones.accentTone,
                        Modifier.weight(1f, fill = false).testTag("timetable.day.note"),
                        icon = if (isLabFat) Lucide.FlaskConical else null,
                    )
                }
            }
            Text(
                if (isToday) "${formatDay(day, "EEEE")}, $summary" else summary,
                Modifier.fitDown(),
                style = MaterialTheme.typography.bodyMedium.nums(),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                softWrap = false,
            )
        }
        AnimatedVisibility(!isToday, enter = fadeIn() + scaleIn(initialScale = 0.8f), exit = fadeOut() + scaleOut(targetScale = 0.8f)) {
            Row {
                Spacer(Modifier.width(8.dp))
                Button(
                    onToday,
                    Modifier.testTag("timetable.today"),
                    variant = ButtonVariant.Tonal,
                    size = ButtonSize.Sm,
                    prefix = Lucide.Undo2,
                ) {
                    Text("Today")
                }
            }
        }
    }
}
