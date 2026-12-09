package vitapmate.features.timetable

import androidx.compose.animation.Crossfade
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.CalendarX
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.ClassDay
import vitapmate.core.DayClass
import vitapmate.core.PageId
import vitapmate.core.Timetable
import vitapmate.core.TimetableDay
import vitapmate.data.Histories
import vitapmate.data.AppCore
import vitapmate.data.SemesterChoice
import vitapmate.data.Settings
import vitapmate.data.TimetableExtraData
import vitapmate.data.TimetablePrefetch
import vitapmate.core.TimetableViewMode
import vitapmate.data.clockMs
import vitapmate.data.clockShiftMin
import vitapmate.data.istDay
import vitapmate.data.rememberPage
import vitapmate.data.zoneNote
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.observability.logAction
import vitapmate.ui.EmptyView
import vitapmate.ui.LocalOpenDetail
import vitapmate.ui.PageScaffold
import vitapmate.ui.is24Hour
import vitapmate.ui.isoWeekday
import vitapmate.ui.mondayOf
import vitapmate.ui.rememberNow
import vitapmate.data.attempt
import vitapmate.data.orNull

@Composable
fun TimetableScreen() {
    val page = rememberPage<Timetable>(PageId.Timetable)
    PageScaffold(
        page.state,
        onRefresh = { page.refresh("user") },
        isEmpty = { it.slots.isEmpty() },
        empty = {
            Box(Modifier.testTag("timetable.empty")) {
                EmptyView(
                    Lucide.CalendarX,
                    "No timetable yet",
                    message = "VTOP has no classes for this semester yet. Once your courses are registered they show up here. Pull down to check again.",
                )
            }
        },
        modifier = Modifier.testTag("screen.timetable"),
        loading = { TimetableSkeleton() },
    ) { TimetableContent(it) }
}

@Composable
private fun TimetableContent(tt: Timetable) {
    var nowRefresh by remember { mutableIntStateOf(0) }
    val now = rememberNow(refreshKey = nowRefresh)
    val today by remember { derivedStateOf { istDay(now.value) } }
    val semester = SemesterChoice.selected
    val insights = Settings.current.calculatedInsights
    var calendars by remember { mutableIntStateOf(0) }
    var freshnessChecked by remember(tt.semesterId, today, insights) { mutableStateOf(!insights) }
    LaunchedEffect(tt.semesterId, today, insights) {
        if (!insights) {
            freshnessChecked = true
            return@LaunchedEffect
        }
        try {
            val core = orNull { AppCore.await() } ?: return@LaunchedEffect
            val beforeCal = withContext(Dispatchers.IO) { orNull { core.cachedCalendar("", tt.semesterId) } }?.months
            val cal = orNull { core.timetableCalendarIfOld(tt.semesterId) } == true
            val calChanged = cal && withContext(Dispatchers.IO) { orNull { core.cachedCalendar("", tt.semesterId) } }?.months != beforeCal
            val beforeExams = withContext(Dispatchers.IO) { orNull { core.cachedExams("", tt.semesterId) } }?.groups
            val exams = orNull { core.timetableExamsIfExamToday(tt.semesterId) } == true
            val examsChanged = exams && withContext(Dispatchers.IO) { orNull { core.cachedExams("", tt.semesterId) } }?.groups != beforeExams
            if (calChanged || examsChanged) calendars++
        } finally {
            freshnessChecked = true
        }
    }
    var histories by remember { mutableIntStateOf(0) }
    LaunchedEffect(tt.semesterId, tt.slots, semester, today, calendars, insights, freshnessChecked) {
        if (!freshnessChecked) return@LaunchedEffect
        if (insights && Settings.current.autoRefresh && Histories.sync("timetable", tt.semesterId) { c, id -> c.staleAttendanceDetails(id, mondayOf(today), TimetablePrefetch.WINDOW) } > 0) histories++
    }
    val initialExtra = remember {
        if (insights) TimetablePrefetch.takeIfReady(mondayOf(today))
        else {
            TimetablePrefetch.clear()
            null
        }
    }
    var extra by remember { mutableStateOf(initialExtra) }
    var skipFirstExtraLoad by remember { mutableStateOf(initialExtra != null) }
    LaunchedEffect(Unit) {
        Log.info("ui.timetable", "mount", fields = mapOf("skeleton_bypassed" to "${initialExtra != null}"))
    }
    LaunchedEffect(tt.semesterId, tt.slots, today, semester, calendars, histories, insights) {
        if (skipFirstExtraLoad) {
            skipFirstExtraLoad = false
            TimetablePrefetch.clear()
            return@LaunchedEffect
        }
        val prefetched = if (insights) TimetablePrefetch.consume(mondayOf(today)) else null
        extra = prefetched ?: flow("timetable.days") { id -> withContext(Dispatchers.IO) { loadExtra(id, tt, today, insights) } }
    }
    val h24 = is24Hour()
    val mode = timetableViewMode()
    // One state for the screen's life (not keyed on the semester: a recreated state leaves
    // callbacks held by the pager writing to the old one); a semester switch goes back to today.
    var selectedDay by rememberSaveable { mutableIntStateOf(isoWeekday(today)) }
    var selectedWeek by rememberSaveable { mutableIntStateOf(0) }
    var daySemester by rememberSaveable { mutableStateOf(semester) }
    LaunchedEffect(semester) {
        if (semester != daySemester) {
            if (daySemester != null) {
                selectedDay = isoWeekday(today)
                selectedWeek = 0
            }
            daySemester = semester
        }
    }
    var sheet by remember { mutableStateOf<DayClass?>(null) }
    val scope = rememberCoroutineScope()
    val ext = extra ?: return TimetableSkeleton()

    LaunchedEffect(mode, selectedDay, selectedWeek, ext) {
        StateRegistry.report(
            "timetable",
            mapOf(
                "view" to mode.name.lowercase(),
                "selectedDay" to selectedDay,
                "selectedWeek" to selectedWeek,
                "semester" to tt.semesterId,
                "slots" to tt.slots.size,
                "attendanceCourses" to ext.attendance.size,
                "zoneNote" to (zoneNote(now.value) != null),
                "sheet" to sheet?.let { classTag(it.slot) },
            ),
        )
    }
    DisposableEffect(Unit) { onDispose { StateRegistry.remove("timetable") } }

    fun select(week: Int, day: Int, how: String) {
        selectedWeek = week
        selectedDay = day
        scope.logAction("timetable.day", "ui.timetable", "week $week day $day", mapOf("week" to "$week", "day" to "$day", "how" to how))
    }
    fun open(c: DayClass, from: String) {
        sheet = c
        scope.launch {
            flow("timetable.class") { id ->
                Log.info("ui.timetable", "open class", id, mapOf("code" to c.slot.code, "tag" to classTag(c.slot), "from" to from, "attendance" to "${ext.attendance.forSlot(c.slot) != null}"))
            }
        }
    }

    Column(Modifier.fillMaxSize()) {
        Crossfade(mode, Modifier.weight(1f), label = "timetable-view") { m ->
            if (m == TimetableViewMode.AGENDA) {
                AgendaView(
                    ext.days,
                    ext.attendance,
                    selectedWeek,
                    selectedDay,
                    ::select,
                    ::open,
                    now,
                    h24,
                    Modifier.testTag("timetable.agenda"),
                    onBoundary = { nowRefresh++ },
                )
            } else {
                val classDays = remember(tt.slots) { tt.slots.map { it.day + 1 }.distinct().sorted() }
                WeeklyGrid(
                    classDays,
                    tt.slots,
                    window = ext.days,
                    now = now,
                    h24 = h24,
                    onOpen = { s -> open(ext.days.getOrNull(s.day)?.classes?.firstOrNull { it.slot == s } ?: DayClass(s, ClassDay.HELD, false, null), "weekly") },
                    modifier = Modifier.testTag("timetable.weekly"),
                )
            }
        }
    }
    val openDetail = LocalOpenDetail.current
    sheet?.let { c ->
        val labFat = c.state == ClassDay.LAB_FAT
        ClassSheet(
            c.slot,
            if (!insights || labFat) null else ext.attendance.forSlot(c.slot),
            labFat,
            h24,
            showAttendance = insights,
            onDismiss = { sheet = null },
            onOpenAttendance = { record ->
                sheet = null
                scope.logAction("timetable.attendance", "ui.timetable", "open attendance ${record.key}", mapOf("course" to record.key))
                openDetail.open("attendance", record.key, record.name.ifBlank { record.code })
            },
        )
    }
}

private suspend fun loadExtra(flow: String, tt: Timetable, today: Int, insights: Boolean): TimetableExtraData {
    val from = mondayOf(today)
    fun bareDays() = (0 until TimetablePrefetch.WINDOW).map { i ->
        val d = from + i
        TimetableDay(d, tt.slots.filter { it.day + 1 == isoWeekday(d) }.map { DayClass(it, ClassDay.HELD, false, null) }, null, null, false, false, true, false, emptyList(), 0, null)
    }
    if (!insights) return TimetableExtraData(bareDays(), emptyList())
    val core = orNull { AppCore.await() } ?: return TimetableExtraData(bareDays(), emptyList())
    val days = attempt {
        core.timetableDays(flow, from, TimetablePrefetch.WINDOW).takeIf { it.size >= TimetablePrefetch.MIN_DAYS } ?: error("only some days")
    }.getOrElse { e ->
        Log.warn("ui.timetable", "agenda days unavailable, timetable only", flow, mapOf("error" to e.toString().take(200)))
        bareDays()
    }
    val attendance = try {
        core.cachedAttendance(flow)?.courses.orEmpty()
    } catch (e: Exception) {
        Log.warn("ui.timetable", "attendance cache unreadable", flow, mapOf("error" to e.toString().take(200)))
        emptyList()
    }
    Log.info(
        "ui.timetable",
        "days",
        flow,
        mapOf(
            "from" to "$from",
            "days" to "${days.size}",
            "today_classes" to "${days.getOrNull(today - from)?.let(::meeting)?.size ?: 0}",
            "attendance" to "${attendance.size}",
            "zone_note" to "${zoneNote(clockMs()) != null}",
            "clock_shift_min" to "$clockShiftMin",
        ),
    )
    return TimetableExtraData(days, attendance)
}
