package vitapmate.features.attendance

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.BadgeCheck
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.CircleDot
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.X
import vitapmate.core.AttendedClass
import vitapmate.core.ClassStatus
import vitapmate.ui.AppTheme
import vitapmate.ui.SectionCard
import vitapmate.ui.Space
import vitapmate.ui.StatusChip
import vitapmate.ui.Tone
import vitapmate.ui.clock
import vitapmate.ui.connected
import vitapmate.ui.formatDay
import vitapmate.ui.is24Hour
import vitapmate.ui.nums
import vitapmate.ui.labelSmallSemiBold
import vitapmate.ui.tappable

internal fun LazyListScope.classHistory(
    classes: List<AttendedClass>,
    showCounts: Boolean = true,
    odMarked: (AttendedClass) -> Boolean = { false },
    onToggleOd: ((AttendedClass) -> Unit)? = null,
) {
    if (classes.isEmpty()) {
        item("history") {
            SectionCard(Modifier.fillMaxWidth().testTag("attendance.detail.history"), title = "Classes", shape = AppTheme.shapes.extraLargeIncreased) {
                Text("None posted yet", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        return
    }
    val months = classes.groupBy { formatDay(it.day, "MMMM yyyy") }
    months.entries.forEachIndexed { i, (month, rows) ->
        item("history.$month") {
            val posted = rows.count { it.status != null && it.status != ClassStatus.OTHER }
            val present = rows.count { it.status == ClassStatus.PRESENT || it.status == ClassStatus.ON_DUTY }
            Column(Modifier.fillMaxWidth().then(if (i == 0) Modifier.testTag("attendance.detail.history") else Modifier)) {
                Row(Modifier.padding(start = Space.sm, end = Space.sm, bottom = Space.sm), verticalAlignment = Alignment.CenterVertically) {
                    Text(month, Modifier.weight(1f), style = MaterialTheme.typography.titleMediumEmphasized)
                    if (showCounts) {
                        Text("$present/$posted", style = MaterialTheme.typography.labelLarge.nums(), fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                val outer = AppTheme.shapes.cornerRadius(22.dp)
                val inner = AppTheme.shapes.cornerRadius(6.dp)
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    rows.forEachIndexed { r, row -> ClassRow(row, connected(r, rows.size, outer, inner, vertical = true), odMarked(row), onToggleOd) }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ClassRow(row: AttendedClass, shape: Shape, odMarked: Boolean, onToggleOd: ((AttendedClass) -> Unit)?) {
    val scheme = MaterialTheme.colorScheme
    val h24 = is24Hour()
    val (label, tone) = if (odMarked) "OD pending" to AppTheme.tones.accentTone else row.status.look()
    val tint = row.status == ClassStatus.ABSENT || row.status == ClassStatus.ON_DUTY
    Row(
        Modifier.fillMaxWidth()
            .then(
                if (row.status == ClassStatus.ABSENT && onToggleOd != null) {
                    Modifier.tappable({ onToggleOd(row) }, if (odMarked) "Unmark OD pending" else "Mark OD pending", Role.Button, haptic = true, pressedScale = 1.02f)
                } else {
                    Modifier
                },
            )
            .background(AppTheme.colors.card, shape).padding(start = 10.dp, end = Space.md, top = 10.dp, bottom = 10.dp)
            .testTag("attendance.detail.history.${row.day}"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            Modifier.size(44.dp).background(if (tint) tone.subtle else scheme.surfaceContainer, AppTheme.shapes.tile),
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val ink = if (tint) tone.onSubtle else scheme.onSurface
            Text(formatDay(row.day, "d"), style = MaterialTheme.typography.titleSmallEmphasized.nums(fontWeight = FontWeight.W800, lineHeight = 18.sp), color = ink)
            Text(formatDay(row.day, "EEE"), style = MaterialTheme.typography.labelSmallSemiBold, color = ink.copy(alpha = 0.8f))
        }
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            val time = row.start?.let { start -> row.end?.let { "${clock(start, h24)}–${clock(it, h24)}" } ?: clock(start, h24) }
            Text(
                // A long row wraps between its times, never before "AM" or "PM".
                listOfNotNull(row.slot.ifBlank { null }, time?.replace(' ', '\u00A0')?.replace("–", "–\u200B")).joinToString(" · "),
                style = MaterialTheme.typography.bodyMediumEmphasized.nums(),
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            if (row.remark.isNotBlank()) {
                Text(row.remark, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
            }
        }
        Spacer(Modifier.width(Space.sm))
        StatusChip(
            label,
            tone,
            icon = if (odMarked) Lucide.Clock else when (row.status) {
                ClassStatus.PRESENT -> Lucide.Check
                ClassStatus.ON_DUTY -> Lucide.BadgeCheck
                ClassStatus.ABSENT -> Lucide.X
                ClassStatus.OTHER -> Lucide.CircleDot
                null -> Lucide.Clock
            },
        )
    }
}

@Composable
internal fun ClassStatus?.look(): Pair<String, Tone> {
    val tones = AppTheme.tones
    val neutral = MaterialTheme.colorScheme.run { Tone(outline, surfaceContainerHigh, onSurfaceVariant) }
    return when (this) {
        ClassStatus.PRESENT -> "Present" to tones.success
        ClassStatus.ON_DUTY -> "On duty" to tones.accentTone
        ClassStatus.ABSENT -> "Absent" to tones.danger
        ClassStatus.OTHER -> "Marked" to neutral
        null -> "Not posted" to neutral
    }
}
