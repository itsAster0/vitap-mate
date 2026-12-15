package vitapmate.features.attendance

import androidx.compose.animation.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.ChevronLeft
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Lucide
import vitapmate.core.AttendedClass
import vitapmate.core.ClassStatus
import vitapmate.data.clockMs
import vitapmate.data.epochDayOf
import vitapmate.ui.AppTheme
import vitapmate.ui.SectionCard
import vitapmate.ui.Space
import vitapmate.ui.Tone
import vitapmate.ui.connected
import vitapmate.ui.formatDay
import vitapmate.ui.isoWeekday
import vitapmate.ui.nums

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun ClassCalendar(
    classes: List<AttendedClass>,
    showTally: Boolean = true,
    odCounts: Map<Int, Int> = emptyMap(),
    onToggleOdDay: ((Int) -> Unit)? = null,
) {
    val byDay = remember(classes) {
        classes.groupBy { it.day }.mapValues { (_, day) -> day.map { it.status }.sortedByDescending(::rank) }
    }
    val months = remember(byDay) { byDay.keys.map { firstOfMonth(it) }.distinct().sorted() }
    if (months.isEmpty()) return
    var index by rememberSaveable(months.size) { mutableIntStateOf(months.lastIndex) }
    val i = index.coerceIn(0, months.lastIndex)
    val scheme = MaterialTheme.colorScheme
    SectionCard(Modifier.fillMaxWidth().testTag("attendance.detail.calendar"), shape = AppTheme.shapes.extraLargeIncreased) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(
                    formatDay(months[i], "MMMM yyyy"),
                    Modifier.testTag("attendance.detail.calendar.month"),
                    style = MaterialTheme.typography.titleMediumEmphasized,
                )
                if (showTally) Tally(months[i], byDay)
            }
            val outer = AppTheme.shapes.cornerRadius(20.dp)
            val inner = AppTheme.shapes.cornerRadius(8.dp)
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                FilledTonalIconButton({ index = i - 1 }, Modifier.size(44.dp, 40.dp).testTag("attendance.detail.calendar.prev"), enabled = i > 0, shape = connected(0, 2, outer, inner)) {
                    Icon(Lucide.ChevronLeft, "Previous month", Modifier.size(20.dp))
                }
                FilledTonalIconButton({ index = i + 1 }, Modifier.size(44.dp, 40.dp).testTag("attendance.detail.calendar.next"), enabled = i < months.lastIndex, shape = connected(1, 2, outer, inner)) {
                    Icon(Lucide.ChevronRight, "Next month", Modifier.size(20.dp))
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = Space.md, bottom = Space.xs)) {
            listOf("M", "T", "W", "T", "F", "S", "S").forEachIndexed { col, d ->
                Text(
                    d,
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.labelMedium,
                    color = scheme.onSurfaceVariant.copy(alpha = if (col >= 5) WEEKEND else 1f),
                    textAlign = TextAlign.Center,
                )
            }
        }
        val spatial = MaterialTheme.motionScheme.defaultSpatialSpec<IntOffset>()
        val effects = MaterialTheme.motionScheme.defaultEffectsSpec<Float>()
        AnimatedContent(
            months[i],
            transitionSpec = {
                val dir = if (targetState > initialState) 1 else -1
                (slideInHorizontally(spatial) { it / 4 * dir } + fadeIn(effects)) togetherWith (slideOutHorizontally(spatial) { -it / 4 * dir } + fadeOut(effects))
            },
            label = "calendar-month",
        ) { first ->
            Month(first, byDay, odCounts, onToggleOdDay)
        }
        FlowRow(Modifier.padding(top = Space.md), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
            for (status in listOf(ClassStatus.PRESENT, ClassStatus.ON_DUTY, ClassStatus.ABSENT, null)) {
                val (label, tone) = status.look()
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.size(10.dp).background(tone.base, AppTheme.shapes.pill))
                    Text(label, Modifier.padding(start = 5.dp), style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant)
                }
            }
            if (odCounts.isNotEmpty()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "OD",
                        style = MaterialTheme.typography.labelSmall,
                        fontWeight = FontWeight.ExtraBold,
                        color = AppTheme.tones.accentTone.onSubtle,
                    )
                    Text("OD pending", Modifier.padding(start = 5.dp), style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant)
                }
            }
        }
        if (onToggleOdDay != null && byDay.values.any { ClassStatus.ABSENT in it }) {
            Text(
                if (odCounts.isEmpty()) "Tap an absent day to mark OD pending · use the class list below for specific classes" else "OD pending until VTOP posts it · tap the day again to unmark",
                Modifier.padding(top = Space.sm).testTag("attendance.detail.calendar.od.hint"),
                style = MaterialTheme.typography.bodySmall,
                color = scheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun Tally(first: Int, byDay: Map<Int, List<ClassStatus?>>) {
    val inMonth = byDay.filterKeys { firstOfMonth(it) == first }.values.flatten()
    val absent = inMonth.count { it == ClassStatus.ABSENT }
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val danger = AppTheme.tones.danger.base
    Text(
        buildAnnotatedString {
            withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append("${inMonth.size}") }
            append(if (inMonth.size == 1) " class" else " classes")
            if (absent > 0) {
                append(" · ")
                withStyle(SpanStyle(color = danger, fontWeight = FontWeight.SemiBold)) { append("$absent absent") }
            }
        },
        Modifier.testTag("attendance.detail.calendar.tally"),
        style = MaterialTheme.typography.bodySmall.nums(),
        color = muted,
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Month(first: Int, byDay: Map<Int, List<ClassStatus?>>, odCounts: Map<Int, Int>, onToggleOdDay: ((Int) -> Unit)?) {
    val scheme = MaterialTheme.colorScheme
    val leading = isoWeekday(first) - 1
    val length = daysInMonth(first)
    val today = remember { epochDayOf(clockMs()) }
    val tile = AppTheme.shapes.pill
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        for (week in 0 until (leading + length + 6) / 7) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                for (col in 0 until 7) {
                    val n = week * 7 + col - leading
                    val day = first + n
                    val inMonth = n in 0 until length
                    val statuses = if (inMonth) byDay[day] else null
                    val tone: Tone? = statuses?.first()?.look()?.second
                    val odCount = if (inMonth) odCounts[day] ?: 0 else 0
                    val odPending = odCount > 0
                    val pips = statuses?.takeIf { it.size > 1 && !odPending }
                    Box(
                        Modifier.weight(1f).height(42.dp)
                            .then(if (inMonth) Modifier.testTag("attendance.detail.calendar.$day") else Modifier)
                            .then(if (tone != null) Modifier.background(tone.subtle, tile) else Modifier)
                            .then(if (inMonth && day == today) Modifier.border(2.dp, scheme.primary, tile) else Modifier)
                            .then(
                                if (onToggleOdDay != null && statuses?.contains(ClassStatus.ABSENT) == true) {
                                    Modifier.clip(tile).clickable(onClickLabel = if (odPending) "Unmark OD pending" else "Mark OD pending") { onToggleOdDay(day) }
                                } else {
                                    Modifier
                                },
                            ),
                        Alignment.Center,
                    ) {
                        if (!inMonth) return@Box
                        Text(
                            "${n + 1}",
                            Modifier.padding(bottom = if (pips != null || odPending) 6.dp else 0.dp),
                            style = MaterialTheme.typography.labelLarge.nums(),
                            fontWeight = when {
                                tone != null -> FontWeight.ExtraBold
                                day == today -> FontWeight.Bold
                                else -> FontWeight.Normal
                            },
                            color = when {
                                tone != null -> tone.onSubtle
                                day == today -> scheme.primary
                                else -> scheme.onSurfaceVariant.copy(alpha = if (col >= 5) WEEKEND else IDLE)
                            },
                        )
                        if (odPending) {
                            Text(
                                if (odCount > 1) "OD ×$odCount" else "OD",
                                Modifier.align(Alignment.BottomCenter).padding(bottom = 3.dp).testTag("attendance.detail.calendar.od.$day"),
                                style = MaterialTheme.typography.labelSmall.nums(fontSize = 9.sp, lineHeight = 10.sp),
                                fontWeight = FontWeight.ExtraBold,
                                color = AppTheme.tones.accentTone.onSubtle,
                            )
                        }
                        if (pips != null) {
                            Row(
                                Modifier.align(Alignment.BottomCenter).padding(bottom = 7.dp),
                                horizontalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                for (s in pips.take(4)) {
                                    Box(Modifier.size(width = 6.dp, height = 3.dp).background(s.look().second.base, tile))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private const val IDLE = 0.75f
private const val WEEKEND = 0.45f

private fun rank(s: ClassStatus?) = when (s) {
    ClassStatus.ABSENT -> 4
    ClassStatus.ON_DUTY -> 3
    ClassStatus.PRESENT -> 2
    ClassStatus.OTHER -> 1
    null -> 0
}

private fun civilFromEpochDay(day: Int): Triple<Int, Int, Int> {
    val z = day.toLong() + 719_468L
    val era = (if (z >= 0L) z else z - 146_096L) / 146_097L
    val doe = (z - era * 146_097L).toInt()
    val yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365
    val y = yoe + (era * 400L).toInt()
    val doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    val mp = (5 * doy + 2) / 153
    val d = doy - (153 * mp + 2) / 5 + 1
    val m = mp + if (mp < 10) 3 else -9
    return Triple(y + if (m <= 2) 1 else 0, m, d)
}

internal fun firstOfMonth(day: Int): Int {
    val (_, _, dom) = civilFromEpochDay(day)
    return day - dom + 1
}

internal fun daysInMonth(first: Int): Int {
    val (year, month, _) = civilFromEpochDay(first)
    return when (month) {
        1, 3, 5, 7, 8, 10, 12 -> 31
        4, 6, 9, 11 -> 30
        2 -> if (year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)) 29 else 28
        else -> 30
    }
}
