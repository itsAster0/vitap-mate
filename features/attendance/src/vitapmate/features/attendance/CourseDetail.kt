package vitapmate.features.attendance

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.ui.text.style.*
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.BadgeCheck
import com.composables.icons.lucide.Calculator
import com.composables.icons.lucide.List
import com.composables.icons.lucide.RefreshCw
import vitapmate.core.PageActivity
import vitapmate.core.PageId
import vitapmate.data.Histories
import vitapmate.data.PageState
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.*
import androidx.compose.ui.layout.layout
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.foundation.background
import kotlin.math.roundToInt
import kotlinx.coroutines.launch
import vitapmate.core.AttendanceCourse
import vitapmate.core.AttendanceDetail
import vitapmate.core.AttendedClass
import vitapmate.core.ClassStatus
import vitapmate.core.OdMark
import vitapmate.core.SettingChange
import vitapmate.core.odMarksReconciled
import vitapmate.core.odMarksToggle
import vitapmate.core.odPendingCount
import vitapmate.core.projectAttendance
import vitapmate.core.attendanceThreshold
import vitapmate.data.Settings
import vitapmate.data.rememberPage
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.observability.logAction
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ButtonVariant
import vitapmate.ui.InsightsHint
import vitapmate.ui.SectionCard
import vitapmate.ui.clock
import vitapmate.ui.formatDay
import vitapmate.ui.is24Hour
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.PageScaffold
import vitapmate.ui.AppTheme
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.IconAction
import vitapmate.ui.KindChip
import vitapmate.ui.Space
import vitapmate.ui.UpdatedFooter
import vitapmate.ui.connected
import vitapmate.ui.nums
import vitapmate.ui.rememberSyncedPager
import vitapmate.ui.labelSmallSemiBold
import vitapmate.ui.system.IconActionKind

private enum class DetailTab(val label: String) { Overview("Overview"), Calculator("Calculator") }

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun CourseDetail(key: String, title: String? = null) {
    val page = rememberPage<AttendanceDetail>(PageId.AttendanceDetail, item = key)
    val scope = rememberCoroutineScope()
    var tab by rememberSaveable(key) { mutableStateOf(DetailTab.Overview) }
    DisposableEffect(key) { onDispose { StateRegistry.remove("ui.attendance.detail") } }
    // A history fetched in the background while this is open: re-read the saved copy without
    // making another request.
    val arrived = Histories.arrived[key]
    var shownArrival by remember { mutableStateOf(arrived) }
    LaunchedEffect(arrived) {
        if (arrived != shownArrival) {
            shownArrival = arrived
            page.reloadCache()
        }
    }
    val state = page.state
    val ready = state as? PageState.Ready
    val busy = state is PageState.Loading || ready?.activity is PageActivity.Refreshing
    // The title, and beside it the refresh (a pull would drag the sheet).
    if (title != null) Row(Modifier.fillMaxWidth().padding(start = Space.xl, end = Space.sm, bottom = Space.xs), verticalAlignment = Alignment.CenterVertically) {
        Text(
            title,
            Modifier.weight(1f),
            style = MaterialTheme.typography.titleMediumEmphasized,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        IconAction(
            onPress = if (!busy) ({ scope.launch { page.refresh("button") } }) else null,
            label = "Refresh",
            modifier = Modifier.testTag("attendance.detail.refresh"),
            kind = IconActionKind.Plain,
        ) {
            if (busy) LoadingIndicator(Modifier.size(24.dp)) else Icon(Lucide.RefreshCw, "Refresh", Modifier.size(20.dp))
        }
    }
    PageScaffold(state, { page.refresh(if (title != null) "retry" else "pull") }, isEmpty = { false }, empty = {}, pullToRefresh = title == null) { detail ->
        val course = detail.course
        val insights = Settings.current.calculatedInsights
        // OD-pending marks are local only: they clear themselves once VTOP
        // posts the class present or on duty.
        val odMarks = Settings.current.odMarks
        val courseOdMarks = odMarks.filter { it.courseKey == course.key }
        val pendingOd = remember(odMarks, detail) { odPendingCount(odMarks, course, detail.classes) }
        LaunchedEffect(detail, odMarks) {
            val next = odMarksReconciled(odMarks, course.key, detail.classes)
            if (next != odMarks) {
                Settings.set(SettingChange.OdMarks(next))
                scope.logAction(
                    "attendance.detail.od",
                    "ui.attendance",
                    "od posted ${course.key}",
                    mapOf("course" to course.key, "cleared" to "${odMarks.size - next.size}"),
                )
            }
        }
        // The summary can post the OD before the history does: fetch the
        // history once so the mark clears on this visit, not a later one.
        val historyAttended = detail.classes.count {
            it.status == ClassStatus.PRESENT || it.status == ClassStatus.ON_DUTY
        } * if (course.isLab) 2 else 1
        var odRefreshFor by rememberSaveable(course.key) { mutableStateOf(0L) }
        LaunchedEffect(detail.updatedAt, courseOdMarks.isNotEmpty(), course.attended, historyAttended) {
            if (courseOdMarks.isNotEmpty() && course.attended > historyAttended && odRefreshFor != detail.updatedAt) {
                odRefreshFor = detail.updatedAt
                page.refresh("od-posted")
            }
        }
        val unmarkOd: (OdMark) -> Unit = { mark ->
            Settings.set(SettingChange.OdMarks(odMarksToggle(Settings.current.odMarks, listOf(mark))))
            scope.logAction(
                "attendance.detail.od",
                "ui.attendance",
                "od unmark ${course.key}",
                mapOf("course" to course.key, "day" to "${mark.day}", "slot" to mark.slot),
            )
        }
        val toggleOd: (List<AttendedClass>) -> Unit = { classes ->
            val toggle = classes.filter { it.status == ClassStatus.ABSENT }
                .map { OdMark(course.key, it.day, it.slot, it.start) }
            if (toggle.isNotEmpty()) {
                val next = odMarksToggle(Settings.current.odMarks, toggle)
                Settings.set(SettingChange.OdMarks(next))
                scope.logAction(
                    "attendance.detail.od",
                    "ui.attendance",
                    "od toggle ${course.key}",
                    mapOf("course" to course.key, "classes" to "${toggle.size}", "marked" to "${next.count { it.courseKey == course.key }}"),
                )
            }
        }
        if (!insights && tab != DetailTab.Overview) tab = DetailTab.Overview
        LaunchedEffect(detail, tab, insights) {
            StateRegistry.report(
                "ui.attendance.detail",
                mapOf(
                    "course" to course.key,
                    "tab" to tab.name.lowercase(),
                    "standing" to course.standing.name,
                    "classes" to detail.classes.size,
                    "notPosted" to detail.classes.count { it.status == null },
                    "plans" to if (insights) detail.plans.size else 0,
                ),
            )
        }
        Column(Modifier.fillMaxSize().testTag("attendance.detail")) {
            if (!insights) {
                Overview(detail, insights = false, courseOdMarks, pendingOd, toggleOd, unmarkOd)
            } else {
                val pager = rememberSyncedPager(DetailTab.entries, tab) { landed ->
                    tab = landed
                    flow("attendance.detail.tab") { id -> Log.info("ui.attendance", "tab ${landed.name.lowercase()} (swipe)", id, mapOf("tab" to landed.name.lowercase(), "by" to "swipe", "course" to course.key)) }
                }
                ConnectedChoice(
                    DetailTab.entries,
                    DetailTab.entries[pager.targetPage],
                    { t ->
                        tab = t
                        scope.launch { pager.animateScrollToPage(t.ordinal) }
                        scope.launch {
                            flow("attendance.detail.tab") { id -> Log.info("ui.attendance", "tab ${t.name.lowercase()}", id, mapOf("tab" to t.name.lowercase(), "by" to "tap", "course" to course.key)) }
                        }
                    },
                    tag = "attendance.detail.tab",
                    position = { pager.currentPage + pager.currentPageOffsetFraction },
                    key = { it.name.lowercase() },
                    label = { it.label },
                    icon = { if (it == DetailTab.Overview) Lucide.List else Lucide.Calculator },
                    modifier = Modifier.padding(horizontal = Space.lg, vertical = Space.xs),
                )
                HorizontalPager(pager, Modifier.weight(1f), key = { DetailTab.entries[it].name }) { i ->
                    when (DetailTab.entries[i]) {
                        DetailTab.Overview -> Overview(detail, insights = true, courseOdMarks, pendingOd, toggleOd, unmarkOd)
                        DetailTab.Calculator -> Calculator(course, detail.plans, pendingOd = pendingOd)
                    }
                }
            }
        }
    }
}

@Composable
private fun Overview(
    detail: AttendanceDetail,
    insights: Boolean,
    odMarks: List<OdMark>,
    pendingOd: Int,
    toggleOd: (List<AttendedClass>) -> Unit,
    unmarkOd: (OdMark) -> Unit,
) {
    val course = detail.course
    LazyColumn(
        Modifier.fillMaxSize().testTag("attendance.detail.overview"),
        contentPadding = PaddingValues(
            start = Space.lg,
            top = Space.lg,
            end = Space.lg,
            bottom = LocalContentPadding.current.calculateBottomPadding() + Space.xl,
        ),
        verticalArrangement = Arrangement.spacedBy(Space.lg),
    ) {
        item("hero") { Hero(course, insights, over = detail.plans.any { it.semesterOver }, pendingOd = pendingOd) }
        if (!insights) item("insights.hint") { InsightsHint() }
        if (insights && detail.classes.any { it.status != null }) item("insights") { Insights(detail) }
        if (detail.classes.isNotEmpty()) item("calendar") {
            ClassCalendar(
                detail.classes,
                showTally = insights,
                odCounts = odMarks.groupingBy { it.day }.eachCount(),
                onToggleOdDay = { day -> toggleOd(detail.classes.filter { it.day == day }) },
            )
        }
        if (odMarks.isNotEmpty()) item("od.pending") {
            SectionCard(Modifier.fillMaxWidth().testTag("attendance.detail.od.list"), title = "OD pending", shape = AppTheme.shapes.extraLargeIncreased) {
                Text(
                    "These classes count as on duty here until VTOP posts them. Tap one to unmark.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                FlowRow(Modifier.padding(top = Space.md), horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalArrangement = Arrangement.spacedBy(Space.sm)) {
                    for (mark in odMarks.sortedWith(compareBy({ it.day }, { it.start ?: 0 }))) {
                        val cls = detail.classes.firstOrNull { it.day == mark.day && it.slot == mark.slot && it.start == mark.start }
                        val time = cls?.start?.let { start -> cls.end?.let { " ${clock(start, is24Hour())}–${clock(it, is24Hour())}" } ?: " ${clock(start, is24Hour())}" } ?: ""
                        Button(
                            { unmarkOd(mark) },
                            Modifier.testTag("attendance.detail.od.list.${mark.day}.${mark.slot}"),
                            variant = ButtonVariant.Tonal,
                            size = ButtonSize.Sm,
                            prefix = Lucide.BadgeCheck,
                        ) { Text("${formatDay(mark.day, "d MMM")} · ${mark.slot}$time") }
                    }
                }
            }
        }
        classHistory(
            detail.classes,
            showCounts = insights,
            odMarked = { cls -> odMarks.any { it.day == cls.day && it.slot == cls.slot && it.start == cls.start } },
            onToggleOd = { cls -> toggleOd(listOf(cls)) },
        )
        item("updated") { UpdatedFooter() }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Hero(course: AttendanceCourse, insights: Boolean, over: Boolean, pendingOd: Int = 0) {
    val standing = course.standing
    val tone = when {
        insights -> standing.tone()
        course.debarred -> AppTheme.tones.danger
        course.total == 0 -> Standing.NoClasses.tone()
        else -> AppTheme.tones.accentTone
    }
    val ink = tone.onSubtle
    val card = AppTheme.colors.card
    val confirmedLabel = if (insights) course.percentLabel else course.reportedPercentLabel
    // The headline always shows VTOP's confirmed figure; while OD is
    // pending the note below shows the calculated with-OD figure inline so
    // projected and confirmed are never confused. Standing, debar and the
    // skip advice above stay on confirmed data only.
    val withOd = if (pendingOd > 0) remember(course, pendingOd) { projectAttendance(course, 0, 0, pendingOd) } else null
    val percentLabel = confirmedLabel
    val hasPercent = if (insights) course.total > 0 else course.reportedPercent != null
    val barPercent = if (insights) course.percent else (course.reportedPercent ?: 0.0)
    Column(
        Modifier.fillMaxWidth().background(tone.subtle, AppTheme.shapes.dialog).padding(start = 6.dp, end = 6.dp, top = 18.dp, bottom = Space.md)
            .testTag("attendance.detail.hero"),
    ) {
        Column(Modifier.padding(horizontal = Space.md)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    listOf(course.code, course.faculty).filter { it.isNotBlank() }.joinToString(" · "),
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = ink.copy(alpha = 0.85f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.width(Space.sm))
                KindChip(course.isLab, fill = card)
            }
            Row(Modifier.padding(top = 6.dp), verticalAlignment = Alignment.Bottom) {
                Text(
                    buildAnnotatedString {
                        append(percentLabel.removeSuffix("%"))
                        if (hasPercent) withStyle(SpanStyle(fontSize = 36.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.7).sp)) { append("%") }
                    },
                    style = MaterialTheme.typography.displayLargeEmphasized.nums(fontSize = 76.sp, lineHeight = 72.sp, letterSpacing = (-4).sp),
                    color = ink,
                    maxLines = 1,
                )
                Column(Modifier.weight(1f).padding(start = Space.md, bottom = Space.sm), horizontalAlignment = Alignment.End) {
                    if (insights) {
                        (course.debarLine ?: course.advice(showSkip = Settings.current.effectiveSkipAdvice()).takeIf { !over })?.let {
                            Text(it, style = MaterialTheme.typography.titleSmallEmphasized.nums(fontWeight = FontWeight.Bold), color = ink, textAlign = TextAlign.End)
                        }
                        Text(standing.label, style = MaterialTheme.typography.labelMedium, color = ink.copy(alpha = 0.8f), textAlign = TextAlign.End)
                    } else {
                        course.verbatimDebar?.let {
                            Text(it, style = MaterialTheme.typography.titleSmallEmphasized.nums(fontWeight = FontWeight.Bold), color = ink, textAlign = TextAlign.End)
                        }
                    }
                }
            }
            AttendanceLine(
                barPercent,
                tone.base,
                Modifier.padding(top = 18.dp, bottom = if (insights) 0.dp else Space.lg),
                thickness = 14.dp,
                track = ink.copy(alpha = 0.14f),
                halo = tone.subtle,
                showThreshold = insights,
            )
            if (insights) {
                val threshold = remember { attendanceThreshold() }
                Text(
                    "$threshold%",
                    Modifier.fillMaxWidth().padding(top = 2.dp, bottom = Space.lg).layout { m, c ->
                        val p = m.measure(c.copy(minWidth = 0))
                        layout(c.maxWidth, p.height) { p.place((c.maxWidth * (threshold / 100f) - p.width / 2f).roundToInt(), 0) }
                    },
                    style = MaterialTheme.typography.labelSmallSemiBold,
                    color = ink.copy(alpha = 0.75f),
                )
            }
        }
        val stats = if (insights) {
            val attended = course.sessionsAttended
            val held = course.sessionsHeld
            listOf("$attended" to "Attended", "${held - attended}" to "Missed", "$held" to if (course.isLab) "Sessions" else "Classes")
        } else {
            listOf("${course.attended}" to "Attended", "${course.total}" to "Total")
        }
        val outer = AppTheme.shapes.cornerRadius(22.dp)
        val inner = AppTheme.shapes.cornerRadius(8.dp)
        Row(Modifier.fillMaxWidth().testTag("attendance.detail.stats"), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            stats.forEachIndexed { i, (value, label) ->
                Column(Modifier.weight(1f).background(card, connected(i, stats.size, outer, inner)).padding(horizontal = Space.md, vertical = 10.dp)) {
                    Text(value, style = MaterialTheme.typography.headlineSmallEmphasized.nums(fontSize = 24.sp, fontWeight = FontWeight.W800), color = MaterialTheme.colorScheme.onSurface, maxLines = 1)
                    Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                }
            }
        }
        if (pendingOd > 0 && withOd != null) {
            Text(
                odPendingNote(pendingOd, "${withOd.label}%"),
                Modifier.padding(top = Space.md).testTag("attendance.detail.od.with"),
                style = MaterialTheme.typography.bodyMedium.nums(),
                fontWeight = FontWeight.SemiBold,
                color = ink,
            )
        }
    }
}
