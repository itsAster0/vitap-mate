package vitapmate.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import vitapmate.core.DayCell
import vitapmate.data.clockMs
import vitapmate.data.epochDayOf

private const val IDLE = 0.75f
private const val WEEKEND = 0.45f
private val INITIALS = listOf("M", "T", "W", "T", "F", "S", "S")

/**
 * One month of days under weekday initials, sliding when [first] changes. A record dims weekends,
 * rings today and tones its days, with up to four marks or a badge under one; with [pick] only
 * the listed days are outlined and pressable, a toned one picked, and the rest fade.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun DayGrid(first: Int, cells: List<DayCell>, pick: Boolean, square: Boolean, modifier: Modifier, onPress: (DayCell) -> (() -> Unit)?) {
    val scheme = MaterialTheme.colorScheme
    // The month sliding out keeps its own cells.
    val seen = remember { mutableMapOf<Int, Map<Int, DayCell>>() }
    seen[first] = cells.associateBy { it.day }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(if (pick) 4.dp else 0.dp)) {
        Row(Modifier.fillMaxWidth().then(if (pick) Modifier else Modifier.padding(top = Space.md, bottom = Space.xs))) {
            INITIALS.forEachIndexed { col, d ->
                val alpha = if (!pick && col >= 5) WEEKEND else 1f
                Text(d, Modifier.weight(1f), style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant.copy(alpha = alpha), textAlign = TextAlign.Center)
            }
        }
        val spatial = MaterialTheme.motionScheme.defaultSpatialSpec<IntOffset>()
        val effects = MaterialTheme.motionScheme.defaultEffectsSpec<Float>()
        AnimatedContent(
            first,
            transitionSpec = {
                val dir = if (targetState > initialState) 1 else -1
                (slideInHorizontally(spatial) { it / 4 * dir } + fadeIn(effects)) togetherWith (slideOutHorizontally(spatial) { -it / 4 * dir } + fadeOut(effects))
            },
            label = "day-grid",
        ) { month -> Month(month, seen[month].orEmpty(), pick, square, onPress) }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Month(first: Int, cells: Map<Int, DayCell>, pick: Boolean, square: Boolean, onPress: (DayCell) -> (() -> Unit)?) {
    val scheme = MaterialTheme.colorScheme
    val leading = isoWeekday(first) - 1
    val length = daysInMonth(first)
    val today = remember { epochDayOf(clockMs()) }
    val shape = if (square) AppTheme.shapes.medium else AppTheme.shapes.pill
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        for (week in 0 until (leading + length + 6) / 7) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                for (col in 0 until 7) {
                    val n = week * 7 + col - leading
                    val day = first + n
                    val inMonth = n in 0 until length
                    val cell = if (inMonth) cells[day] else null
                    val tone = cell?.tone?.tone()
                    val press = cell?.let(onPress)
                    val badge = cell?.badge
                    val marks = cell?.marks?.takeIf { badge == null && it.size > 1 }
                    val look = when {
                        pick && tone != null -> Modifier.background(tone.subtle, shape).border(1.5.dp, tone.base, shape)
                        pick && cell != null -> Modifier.border(1.dp, scheme.outlineVariant, shape)
                        tone != null -> Modifier.background(tone.subtle, shape)
                        else -> Modifier
                    }
                    Box(
                        Modifier.weight(1f).height(if (pick) 44.dp else 42.dp)
                            .then(look)
                            .then(if (!pick && inMonth && day == today) Modifier.border(2.dp, scheme.primary, shape) else Modifier)
                            .then(
                                when {
                                    press == null -> Modifier
                                    pick -> Modifier.clip(shape).clickable(onClickLabel = cell.label, onClick = press)
                                    else -> Modifier.tappable(press, cell.label, Role.Button, haptic = true)
                                },
                            )
                            .then(cell?.label?.let { label -> Modifier.semantics { contentDescription = label } } ?: Modifier),
                        Alignment.Center,
                    ) {
                        if (!inMonth) return@Box
                        cell?.corner?.let {
                            Text(
                                it,
                                Modifier.align(Alignment.TopEnd).padding(top = 4.dp, end = 5.dp),
                                style = MaterialTheme.typography.labelSmall.nums(fontSize = 9.sp, fontWeight = FontWeight.Bold),
                                color = tone?.onSubtle ?: scheme.onSurfaceVariant,
                            )
                        }
                        cell?.icon?.let {
                            Icon(scriptIcon(it), null, Modifier.size(12.dp).align(Alignment.TopEnd).padding(top = 4.dp, end = 4.dp), tint = tone?.base ?: Color.Unspecified)
                        }
                        Text(
                            "${n + 1}",
                            Modifier.padding(bottom = if (marks != null || badge != null) 6.dp else 0.dp),
                            style = MaterialTheme.typography.labelLarge.nums(),
                            fontWeight = when {
                                pick -> if (cell != null) FontWeight.Bold else FontWeight.Normal
                                tone != null -> FontWeight.ExtraBold
                                day == today -> FontWeight.Bold
                                else -> FontWeight.Normal
                            },
                            color = when {
                                tone != null -> tone.onSubtle
                                pick -> if (cell != null) scheme.onSurface else scheme.onSurfaceVariant.copy(alpha = 0.4f)
                                day == today -> scheme.primary
                                else -> scheme.onSurfaceVariant.copy(alpha = if (col >= 5) WEEKEND else IDLE)
                            },
                        )
                        if (badge != null) {
                            Text(
                                badge,
                                Modifier.align(Alignment.BottomCenter).padding(bottom = 3.dp),
                                style = MaterialTheme.typography.labelSmall.nums(fontSize = 9.sp, lineHeight = 10.sp),
                                fontWeight = FontWeight.ExtraBold,
                                color = (tone ?: AppTheme.tones.accentTone).onSubtle,
                            )
                        }
                        if (marks != null) {
                            Row(Modifier.align(Alignment.BottomCenter).padding(bottom = 7.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                                for (m in marks.take(4)) Box(Modifier.size(width = 6.dp, height = 3.dp).background(m.tone().base, AppTheme.shapes.pill))
                            }
                        }
                    }
                }
            }
        }
    }
}
