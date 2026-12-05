package vitapmate.features.exams

import androidx.compose.animation.*
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.ui.draw.clip
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Calendar
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Lucide
import vitapmate.core.ScheduledPaper
import vitapmate.ui.AppTheme
import vitapmate.ui.Space
import vitapmate.ui.StatusChip
import vitapmate.ui.clock
import vitapmate.ui.formatDay
import vitapmate.ui.formatMinutes
import vitapmate.ui.is24Hour
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.tappable
import vitapmate.ui.Corners

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun ExamCard(
    paper: ScheduledPaper,
    today: Int,
    minute: Int,
    done: Boolean,
    next: Boolean,
    open: Boolean,
    onToggle: () -> Unit,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.large,
) {
    val motion = MaterialTheme.motionScheme
    val h24 = is24Hour()
    val name = paper.name.ifBlank { paper.code }
    Card(
        modifier.fillMaxWidth()
            .tappable(if (done) onToggle else null, name, Role.Button, pressedScale = 0.99f)
            .semantics {
                if (done) stateDescription = if (open) "expanded" else "finished"
                contentDescription = listOfNotNull(
                    name,
                    paper.day?.let { formatDay(it, "EEEE d MMMM") },
                    paper.start?.let { clock(it, h24) },
                    paper.venue,
                    if (next) "next" else null,
                ).joinToString(", ")
            },
        shape = shape,
        colors = CardDefaults.cardColors(containerColor = if (next) AppTheme.tones.accentTone.subtle else AppTheme.colors.card),
    ) {
        if (!done) {
            Full(paper, today, minute, next, h24)
        } else {
            val initialOpen = remember { open }
            var toggled by remember { mutableStateOf(false) }
            if (open != initialOpen) toggled = true
            if (!toggled) {
                if (open) Full(paper, today, minute, next, h24) else Folded(paper, today, h24)
            } else {
                val state = remember { MutableTransitionState(initialOpen) }
                state.targetState = open
                val transition = rememberTransition(state, label = "exam-card")
                transition.AnimatedContent(
                    transitionSpec = {
                        fadeIn(motion.defaultEffectsSpec()) togetherWith fadeOut(motion.fastEffectsSpec()) using
                            SizeTransform(clip = true) { _, _ -> motion.defaultSpatialSpec() }
                    },
                ) { full ->
                    if (full) Full(paper, today, minute, next, h24) else Folded(paper, today, h24)
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Full(paper: ScheduledPaper, today: Int, minute: Int, next: Boolean, h24: Boolean) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val day = paper.day
    Column(Modifier.padding(Space.lg)) {
        if (day != null && day < today) {
            StatusChip(formatDay(day, "EEE d MMM"), tones.accentTone, icon = Lucide.Calendar)
            Spacer(Modifier.height(Space.sm))
        }
        if (next) {
            val start = paper.start
            Row(Modifier.padding(bottom = Space.md), horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalAlignment = Alignment.CenterVertically) {
                StatusChip("Next", tones.accentTone, solid = true)
                if (day == today && start != null && start > minute) {
                    Text("in ${formatMinutes(start - minute)}", style = MaterialTheme.typography.labelLarge.nums(), color = tones.accentTone.onSubtle)
                }
            }
        }
        Row(verticalAlignment = Alignment.Top) {
            Column(Modifier.weight(1f)) {
                Text(paper.name.ifBlank { paper.code }, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Spacer(Modifier.height(2.dp))
                Text(
                    listOf(paper.code, paper.slot).filter { it.isNotBlank() }.joinToString(" · "),
                    style = MaterialTheme.typography.labelMedium,
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                )
            }
            Spacer(Modifier.width(Space.md))
            Column(horizontalAlignment = Alignment.End) {
                Text(
                    paper.start?.let { clock(it, h24) } ?: paper.session ?: "–",
                    style = MaterialTheme.typography.titleMediumEmphasized.nums(),
                )
                paper.end?.let {
                    Text("to ${clock(it, h24)}", style = MaterialTheme.typography.labelMedium.nums(), color = scheme.onSurfaceVariant)
                }
            }
        }
        val facts = listOfNotNull(
            paper.venue?.let { "Venue" to it },
            paper.seatNo?.let { "Seat no." to it },
            paper.seat?.let { "Seat" to it },
            paper.reporting?.let { "Report" to clock(it, h24) },
        )
        val tile = if (next) AppTheme.colors.card else scheme.surfaceContainerHigh
        if (facts.isNotEmpty()) Column(Modifier.padding(top = Space.md).clip(MaterialTheme.shapes.large), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            facts.chunked(2).forEach { row ->
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    row.forEach { (label, value) -> Fact(label, value, tile, next && (label == "Venue" || label == "Seat no."), Modifier.weight(1f)) }
                    if (row.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Fact(label: String, value: String, fill: Color, large: Boolean, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    Column(modifier.background(fill, Corners.tight).padding(horizontal = Space.md, vertical = Space.sm)) {
        Text(label.uppercase(), style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant)
        Spacer(Modifier.height(2.dp))
        Text(value, style = (if (large) MaterialTheme.typography.titleLargeEmphasized else MaterialTheme.typography.titleSmall).nums(), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun Folded(paper: ScheduledPaper, today: Int, h24: Boolean) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val day = paper.day
    Row(Modifier.fillMaxWidth().padding(horizontal = Space.lg, vertical = Space.md), verticalAlignment = Alignment.CenterVertically) {
        if (day != null && day < today) {
            DateBlock(day, neutralTone)
        } else {
            Icon(Lucide.CircleCheck, null, Modifier.size(16.dp), tint = muted)
        }
        Spacer(Modifier.width(Space.md))
        Column(Modifier.weight(1f)) {
            Text(paper.name.ifBlank { paper.code }, style = MaterialTheme.typography.bodyMedium, color = muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
            paper.venue?.let { Text(it, style = MaterialTheme.typography.labelMedium, color = muted, maxLines = 1) }
        }
        paper.start?.let {
            Spacer(Modifier.width(Space.md))
            Text(clock(it, h24), style = MaterialTheme.typography.labelMedium.nums(), color = muted)
        }
        Icon(Lucide.ChevronDown, null, Modifier.padding(start = Space.sm).size(16.dp), tint = muted)
    }
}
