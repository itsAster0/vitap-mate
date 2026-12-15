package vitapmate.features.timetable

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.*
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import com.composables.icons.lucide.Award
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.Hash
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MapPin
import kotlin.math.roundToInt
import vitapmate.core.AttendanceCourse
import vitapmate.core.ClassKind
import vitapmate.core.ClassSlot
import vitapmate.data.Settings
import vitapmate.ui.AppTheme
import vitapmate.ui.clock
import vitapmate.ui.formatMinutes
import vitapmate.ui.nums
import vitapmate.ui.tappable
import androidx.compose.foundation.background
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppSheet
import vitapmate.ui.rememberAppSheetState

internal val WEEKDAYS = listOf("Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday")

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ClassSheet(
    slot: ClassSlot,
    record: AttendanceCourse?,
    labFat: Boolean,
    h24: Boolean,
    showAttendance: Boolean = true,
    onDismiss: () -> Unit,
    onOpenAttendance: (AttendanceCourse) -> Unit = {},
) {
    AppSheet(onDismiss, "timetable.sheet", rememberAppSheetState(halfStop = true)) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = 24.dp, end = 24.dp, bottom = 24.dp)) {
            val lab = slot.kind == ClassKind.LAB
            val tone = if (labFat) AppTheme.tones.warning else if (lab) AppTheme.tones.lab else AppTheme.tones.accentTone
            Row(verticalAlignment = Alignment.Top) {
                Column(Modifier.weight(1f)) {
                    Text(
                        listOf(if (labFat) "Lab FAT" else if (lab) "Lab" else "Theory", slot.code).filter { it.isNotBlank() }.joinToString(" · "),
                        style = MaterialTheme.typography.labelLarge,
                        color = tone.onSubtle,
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(slot.name, style = MaterialTheme.typography.headlineSmallEmphasized)
                }
                Spacer(Modifier.width(12.dp))
                RoomTile(slot.room, slot.block, tone.subtle, tone.onSubtle, size = 80.dp)
            }
            Spacer(Modifier.height(18.dp))
            val big = CornerSize(AppTheme.shapes.cornerRadius(20.dp))
            val small = CornerSize(AppTheme.shapes.cornerRadius(6.dp))
            val credits = slot.credits?.takeIf { it > 0 }?.let { c ->
                val n = if (c % 1.0 == 0.0) c.toLong().toString() else c.toString()
                "$n ${if (n == "1") "credit" else "credits"}"
            }
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                val wide = Modifier.fillMaxWidth()
                SheetTile(Lucide.Clock, "When", "${WEEKDAYS.getOrElse(slot.day) { "" }}, ${clock(slot.start, h24)} – ${clock(slot.end, h24)} · ${formatMinutes(slot.end - slot.start)}", RoundedCornerShape(big, big, small, small), wide)
                SheetTile(Lucide.MapPin, "Where", listOf("Room ${slot.room}", slot.block).filter { it.isNotBlank() }.joinToString(" · "), RoundedCornerShape(small), wide)
                if (slot.faculty.isNotBlank()) FacultyTile(slot.faculty, RoundedCornerShape(small), wide, onLeave = onDismiss)
                Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    val code = "${slot.code} · Slot ${slot.slot}"
                    if (credits == null) {
                        SheetTile(Lucide.Hash, "Code and slot", code, RoundedCornerShape(small, small, big, big), wide)
                    } else {
                        SheetTile(Lucide.Hash, "Code and slot", code, RoundedCornerShape(small, small, small, big), Modifier.weight(3f).fillMaxHeight())
                        SheetTile(Lucide.Award, "Credits", credits, RoundedCornerShape(small, small, big, small), Modifier.weight(2f).fillMaxHeight())
                    }
                }
            }
            if (showAttendance) {
                Spacer(Modifier.height(14.dp))
                when {
                    labFat -> Note("Lab FAT: this session doesn't count towards attendance.")
                    record == null -> Note("No attendance for this course yet. It shows here once VTOP counts a class.")
                    else -> AttendanceBox(record) { onOpenAttendance(record) }
                }
            }
        }
    }
}

/** A labelled fact: [trailing] ends the label's line, [below] follows the text. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SheetTile(
    icon: ImageVector,
    label: String,
    text: String,
    shape: Shape,
    modifier: Modifier = Modifier,
    trailing: @Composable () -> Unit = {},
    below: @Composable () -> Unit = {},
) {
    val scheme = MaterialTheme.colorScheme
    Column(modifier.background(scheme.surfaceContainerHigh, shape).padding(horizontal = 14.dp, vertical = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(icon, null, Modifier.size(14.dp), tint = scheme.onSurfaceVariant)
            Spacer(Modifier.width(6.dp))
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
            trailing()
        }
        Spacer(Modifier.height(3.dp))
        Text(text, style = MaterialTheme.typography.titleSmallEmphasized.nums())
        below()
    }
}

@Composable
private fun Note(text: String) = Text(
    text,
    Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainerHigh, AppTheme.shapes.large).padding(16.dp).testTag("timetable.sheet.note"),
    style = MaterialTheme.typography.bodyMedium,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AttendanceBox(record: AttendanceCourse, onClick: () -> Unit) {
    val tone = toneOf(record)
    val skips = Settings.current.effectiveSkipAdvice()
    Row(
        Modifier.fillMaxWidth()
            .tappable(onClick, "Open attendance details", Role.Button, haptic = true)
            .background(tone.subtle, AppTheme.shapes.extraLarge)
            .padding(16.dp)
            .testTag("timetable.sheet.attendance"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(contentAlignment = Alignment.Center) {
            CircularProgressIndicator(
                progress = { (record.percent / 100).toFloat() },
                modifier = Modifier.size(60.dp),
                color = tone.base,
                trackColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                strokeWidth = 5.dp,
            )
            Text("${record.percent.roundToInt()}", style = MaterialTheme.typography.labelLargeEmphasized.nums(), color = tone.onSubtle)
        }
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(if (skips) record.advice else "Attendance", style = MaterialTheme.typography.titleSmallEmphasized, color = tone.onSubtle)
            Text("${record.attended} of ${record.total} attended", style = MaterialTheme.typography.bodyMedium.nums(), color = tone.onSubtle)
        }
        Spacer(Modifier.width(8.dp))
        Icon(Lucide.ChevronRight, null, Modifier.size(18.dp), tint = tone.onSubtle.copy(alpha = 0.7f))
    }
}
