package vitapmate.features.timetable

import androidx.compose.runtime.*

import androidx.compose.animation.core.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.pager.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import vitapmate.core.AttendanceCourse
import vitapmate.core.ClassDay
import vitapmate.core.ClassKind
import vitapmate.core.DayClass
import vitapmate.core.TimetableDay
import vitapmate.data.Settings
import vitapmate.data.istDay
import vitapmate.data.istMinute
import vitapmate.data.zoneNote
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.UpdatedFooter
import vitapmate.ui.ScrollToTopOnReselect
import vitapmate.ui.formatDay
import vitapmate.ui.isoWeekday

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AgendaView(
    days: List<TimetableDay>,
    attendance: List<AttendanceCourse>,
    selectedWeek: Int,
    selectedDay: Int,
    onSelect: (week: Int, day: Int, how: String) -> Unit,
    onOpen: (DayClass, from: String) -> Unit,
    now: State<Long>,
    h24: Boolean,
    modifier: Modifier = Modifier,
) {
    val ms = now.value // statuses change on minute boundaries
    val today = istDay(ms)
    val minuteNow = istMinute(ms)
    val first = days.first().day
    val weeks = days.size / 7
    val shown = selectedWeek.coerceIn(0, weeks - 1)
    fun weekOf(w: Int) = days.subList(w * 7, w * 7 + 7)
    val week = weekOf(shown)
    fun at(d: Int) = days.getOrNull(d - first)
    fun goTo(date: Int, how: String): (() -> Unit)? =
        if (date - first in 0 until weeks * 7) ({ onSelect((date - first) / 7, isoWeekday(date), how) }) else null

    val pager = rememberPagerState(initialPage = selectedDay - 1) { 7 }
    val weekPager = rememberPagerState(initialPage = shown) { weeks }
    // The collectors outlive recompositions: read the latest day, week and callback, never the
    // first ones (the screen's state is recreated once the semester is known, so a captured
    // callback goes stale).
    val latestDay by rememberUpdatedState(selectedDay)
    val latestWeek by rememberUpdatedState(shown)
    val select by rememberUpdatedState(onSelect)
    LaunchedEffect(selectedDay) {
        if (pager.targetPage != selectedDay - 1) pager.animateScrollToPage(selectedDay - 1, animationSpec = MotionSpring)
    }
    LaunchedEffect(shown) {
        if (weekPager.targetPage != shown) weekPager.animateScrollToPage(shown, animationSpec = MotionSpring)
    }
    LaunchedEffect(pager) {
        snapshotFlow { pager.settledPage }.collect { p -> if (p + 1 != latestDay) select(latestWeek, p + 1, "swipe") }
    }
    LaunchedEffect(weekPager) {
        snapshotFlow { weekPager.settledPage }.collect { w -> if (w != latestWeek) select(w, latestDay, "week_swipe") }
    }
    Column(modifier.fillMaxSize()) {
        HorizontalPager(weekPager, Modifier.fillMaxWidth().testTag("timetable.weeks"), key = { it }) { w ->
            val shownWeek = weekOf(w)
            WeekStrip(
                dates = shownWeek.map { it.day },
                today = if (today - shownWeek.first().day in 0..6) isoWeekday(today) else 0,
                selectedDay = selectedDay,
                position = { pager.currentPage + pager.currentPageOffsetFraction },
                onSelect = { onSelect(w, it, "tap") },
                classCounts = shownWeek.map { meeting(it).size },
                examDays = shownWeek.mapIndexedNotNull { i, d -> if (d.papers.isNotEmpty()) i + 1 else null }.toSet(),
                modifier = Modifier.padding(horizontal = 8.dp),
            )
        }
        Spacer(Modifier.height(12.dp))
        val timeWidth = timeColumnWidth(h24)
        HorizontalPager(pager, Modifier.fillMaxWidth().weight(1f), pageSpacing = 16.dp, beyondViewportPageCount = 1, key = { shown * 7 + it }) { page ->
            val weekday = page + 1
            val listState = rememberLazyListState()
            if (page == pager.currentPage) ScrollToTopOnReselect(listState)
            val d = remember(week[page], today, minuteNow) { AgendaDay(week[page], today, minuteNow) }
            val insights = Settings.current.calculatedInsights
            val groups = remember(d.schedule, d.dayOff) {
                buildList<List<Int>> {
                    var current = mutableListOf<Int>()
                    // A day off lists its classes as one group: none meet, so there is no free time between them.
                    d.schedule.indices.forEach { i ->
                        if (i == 0 || d.dayOff == null && d.gapBefore(i) >= MIN_BREAK) {
                            current = mutableListOf(i)
                            add(current)
                        } else {
                            current += i
                        }
                    }
                }
            }
            val zone = zoneNote(ms)
            LazyColumn(
                Modifier
                    .fillMaxSize()
                    .testTag("timetable.agenda.day.$weekday"),
                state = listState,
                contentPadding = PaddingValues(
                    start = 8.dp,
                    end = 8.dp,
                    bottom = LocalContentPadding.current.calculateBottomPadding() + 16.dp,
                ),
            ) {
                item("heading") {
                    Column(Modifier.padding(horizontal = 4.dp)) {
                        DayHeading(d.day.day, d.isToday, d.slots, d.note, d.noteIsLabFat, onToday = { goTo(today, "today")?.invoke() }, h24 = h24)
                        if (d.slots.isNotEmpty()) {
                            Spacer(Modifier.height(12.dp))
                            DayBar(d.slots.map { it.slot }, minuteNow = if (d.isToday) minuteNow else null)
                        }
                    }
                    Spacer(Modifier.height(16.dp))
                }
                dayContent(
                    d = d,
                    groups = groups,
                    days = ::at,
                    attendance = attendance,
                    today = today,
                    h24 = h24,
                    insights = insights,
                    timeWidth = timeWidth,
                    onOpen = { onOpen(it, "agenda") },
                    onGo = { date -> goTo(date, "next_class_day") },
                )
                if (zone != null) {
                    item("zone") {
                        Spacer(Modifier.height(20.dp))
                        Text(
                            zone,
                            Modifier.fillMaxWidth().padding(horizontal = 8.dp).testTag("timetable.zone"),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                item("updated") { UpdatedFooter(Modifier.padding(top = 8.dp)) }
            }
        }
    }
}

private val Outer = CornerSize(22.dp)
private val Inner = CornerSize(6.dp)
private val ShapeSingle = RoundedCornerShape(Outer, Outer, Outer, Outer)
private val ShapeTop = RoundedCornerShape(Outer, Outer, Inner, Inner)
private val ShapeMiddle = RoundedCornerShape(Inner, Inner, Inner, Inner)
private val ShapeBottom = RoundedCornerShape(Inner, Inner, Outer, Outer)

private val MotionSpring = spring<Float>(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
private fun LazyListScope.dayContent(
    d: AgendaDay,
    groups: List<List<Int>>,
    days: (Int) -> TimetableDay?,
    attendance: List<AttendanceCourse>,
    today: Int,
    h24: Boolean,
    insights: Boolean,
    timeWidth: Dp,
    onOpen: (DayClass) -> Unit,
    onGo: (Int) -> (() -> Unit)?,
) {
    val date = d.day.day
    val minuteNow = d.minuteNow
    item("hero") {
        when {
            d.done -> DaySummary(d.slots, d.labFats, d.isToday, showPosted = insights)
            d.current != null || d.next != null -> FocusCard(d, today, attendance, h24, onOpen, insights = insights)
            else -> FreeDayCard(
                d,
                countdown = if (insights) listOfNotNull(
                    d.day.classDaysLeft.takeIf { it > 0 }?.let { "$it class ${if (it == 1) "day" else "days"} left" },
                    d.day.upcomingExam?.let { "${it.name} starts ${formatDay(it.day, "EEE d MMM")}" },
                ).joinToString(" · ").ifEmpty { null } else null,
                h24 = h24,
            )
        }
    }

    if (d.schedule.isEmpty()) {
        item("week_ahead") { WeekAhead(from = date, days = days, onOpen = onGo, h24 = h24) }
        if (insights) item("attendance_watch") { AttendanceWatch(attendance) }
        return
    }
    item("section_title") {
        SectionTitle(
            if (d.isToday) "Classes" else "Schedule",
            when {
                // Listed but not meeting (an exam day): "No classes" would contradict the list.
                d.slots.isEmpty() -> if (d.isToday) "None meet today" else "None meet"
                d.isToday && d.remaining in 1 until d.slots.size -> "${d.remaining} of ${d.slots.size} left"
                else -> "${d.slots.size} ${if (d.slots.size == 1) "class" else "classes"}"
            },
        )
    }
    groups.forEachIndexed { g, group ->
        val i0 = group.first()
        if (i0 > 0) {
            item("gap.$g") {
                val prev = d.schedule[i0 - 1].slot
                val next = d.schedule[i0].slot
                GapRow(
                    prev.end,
                    next.start,
                    isNow = d.isToday && d.dayOff == null && prev.end <= minuteNow && next.start > minuteNow,
                    done = d.stateOf(d.schedule[i0]).let { it == ClassState.Done || it == ClassState.Now },
                    minuteNow,
                    h24,
                    timeWidth = timeWidth,
                )
            }
        }
        group.forEachIndexed { k, i ->
            item("class.$i") {
                val c = d.schedule[i]
                val off = c.state == ClassDay.OFF
                val labFat = c.state == ClassDay.LAB_FAT
                val isFirstInGroup = k == 0
                val isLastInGroup = k == group.size - 1
                val shape = when {
                    isFirstInGroup && isLastInGroup -> ShapeSingle
                    isFirstInGroup -> ShapeTop
                    isLastInGroup -> ShapeBottom
                    else -> ShapeMiddle
                }
                ClassItem(
                    slot = c.slot,
                    state = d.stateOf(c),
                    shapes = ListItemDefaults.shapes(shape = shape),
                    // A Lab FAT doesn't count towards attendance; a class that doesn't meet has nothing to skip.
                    record = if (!insights || labFat || off) null else attendance.forSlot(c.slot),
                    minuteNow = if (d.isToday && !off) minuteNow else null,
                    labFat = labFat,
                    off = off,
                    lastClass = insights && d.isLastClass(c),
                    clash = insights && c in d.clashes,
                    // On a class day, a lab that doesn't meet says so; a day off says it once, in the card.
                    note = if (off && d.dayOff == null && c.slot.kind == ClassKind.LAB) "No lab" else null,
                    showPosted = insights && d.done && !off && !labFat,
                    posted = c.posted,
                    first = i == 0,
                    last = i == d.schedule.lastIndex,
                    gapAfter = !isLastInGroup,
                    h24 = h24,
                    timeWidth = timeWidth,
                    onOpen = { onOpen(c) },
                )
            }
        }
    }
}
