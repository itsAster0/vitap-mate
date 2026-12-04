package vitapmate.features.attendance

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import com.composables.icons.lucide.CalendarMinus
import androidx.compose.ui.*
import androidx.compose.material3.*
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.ClipboardList
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.core.Attendance
import vitapmate.core.AttendanceCourse
import vitapmate.core.AttendancePlan
import vitapmate.core.PageId
import vitapmate.data.Histories
import vitapmate.data.PageActivity
import vitapmate.data.PageState
import vitapmate.data.Settings
import vitapmate.data.rememberPage
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.observability.logAction
import vitapmate.ui.EmptyView
import vitapmate.ui.InsightsHint
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.PageScaffold
import vitapmate.ui.ScrollToTopOnReselect
import vitapmate.ui.Space
import vitapmate.ui.UpdatedFooter
import vitapmate.ui.rememberSyncedPager

/**
 * Attendance: the saved copy first, then VTOP (`page.attendance`, log src `ui.attendance`).
 * With both kinds, the All/Theory/Lab filter over a pager of the three lists (swipe or tap);
 * a card opens the course in a sheet (kept across rotation and process death). Pull to fetch again; tapping the tab again scrolls the
 * visible list to the top.
 */
@Composable
fun AttendanceScreen() {
    val page = rememberPage<Attendance>(PageId.ATTENDANCE)
    val scope = rememberCoroutineScope()
    var filter by rememberSaveable { mutableStateOf(Kind.All) }
    var open by rememberSaveable { mutableStateOf<String?>(null) }
    var skipDay by rememberSaveable { mutableStateOf(false) }
    val insights = Settings.current.calculatedInsights
    // After each fetch of the summary, histories that fell behind it are fetched again in the
    // background; the refresh spinner doesn't wait. A newer refresh cancels the last run.
    val fresh = (page.state as? PageState.Ready)?.takeIf { it.activity !is PageActivity.Refreshing }?.updatedAt
    var seen by remember { mutableStateOf<Long?>(null) }
    LaunchedEffect(fresh, insights) {
        if (fresh == null || !insights) return@LaunchedEffect
        val before = seen
        seen = fresh
        if (before == null || before == fresh) return@LaunchedEffect
        Histories.sync("attendance") { c, id -> c.mismatchedAttendanceDetails(id) }
    }
    PageScaffold(
        page.state,
        { page.refresh("pull") },
        isEmpty = { it.courses.isEmpty() },
        empty = { EmptyView(Lucide.ClipboardList, "No attendance yet", Modifier.testTag("attendance.empty")) },
    ) { data ->
        // Read again when a history lands too: what is held but not posted yet counts from it.
        val outlook = if (insights) rememberOutlook(data to Histories.arrived.values.sum()) else emptyMap()
        val labs = remember(data.courses) { data.courses.count { it.isLab } }
        // With one kind only there is no filter and no pager.
        val pages = remember(labs, data.courses.size) { if (labs in 1..<data.courses.size) Kind.entries else listOf(Kind.All) }
        val counts = remember(data.courses.size, labs) { mapOf(Kind.All to data.courses.size, Kind.Theory to data.courses.size - labs, Kind.Lab to labs) }
        // A swipe that lands on another list moves the filter with it.
        val pager = rememberSyncedPager(pages, filter) { kind ->
            filter = kind
            flow("attendance.filter") { id -> Log.info("ui.attendance", "filter ${kind.name.lowercase()} (swipe)", id, mapOf("filter" to kind.name.lowercase(), "by" to "swipe")) }
        }
        // One list state per kind, kept across refreshes and process death.
        val lists = Kind.entries.map { rememberLazyListState() }
        ScrollToTopOnReselect(lists[pages[pager.currentPage.coerceIn(0, pages.lastIndex)].ordinal])
        LaunchedEffect(pager.settledPage) {
            val kind = pages.getOrNull(pager.settledPage) ?: return@LaunchedEffect
            StateRegistry.report("ui.attendance", mapOf("filter" to kind.name.lowercase(), "shown" to data.courses.of(kind).size, "debarred" to data.courses.count { it.debarred }))
        }
        val canSkipDay = remember(insights, outlook) { insights && outlook.values.any { it.days.isNotEmpty() } }
        LaunchedEffect(insights) {
            if (!insights && skipDay) skipDay = false
        }
        Column(Modifier.fillMaxSize()) {
            if (pages.size > 1 || canSkipDay) Row(
                Modifier.padding(start = Space.sm, top = Space.xs, end = Space.sm, bottom = Space.sm),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (pages.size > 1) KindFilter(
                    pages[pager.targetPage],
                    counts,
                    onSelect = { kind ->
                        filter = kind
                        scope.launch { pager.animateScrollToPage(pages.indexOf(kind)) }
                        scope.launch {
                            flow("attendance.filter") { id ->
                                Log.info("ui.attendance", "filter ${kind.name.lowercase()}", id, mapOf("filter" to kind.name.lowercase(), "by" to "tap"))
                            }
                        }
                    },
                    { pager.currentPage + pager.currentPageOffsetFraction },
                    Modifier.weight(1f),
                ) else Spacer(Modifier.weight(1f))
                if (canSkipDay) {
                    FilledTonalIconButton(
                        {
                            skipDay = true
                            scope.logAction("attendance.skip_day.open", "ui.attendance", "open skip days")
                        },
                        Modifier.padding(start = Space.sm).testTag("attendance.skip_day.open"),
                    ) { Icon(Lucide.CalendarMinus, "Skip days") }
                }
            }
            HorizontalPager(pager, Modifier.weight(1f).testTag("attendance.pager"), key = { pages[it].name }) { i ->
                CourseList(data.courses.of(pages[i]), lists[pages[i].ordinal], outlook, { open = it }, Modifier.testTag("attendance.list.${pages[i].name.lowercase()}"))
            }
        }
        if (insights && skipDay) SkipDaySheet(data.courses, outlook) { skipDay = false }
        // A course gone after a refresh closes its sheet.
        data.courses.firstOrNull { it.key == open }?.let { course ->
            CourseSheet(course.key, course.name.ifBlank { course.code }) {
                open = null
                scope.logAction("attendance.detail.close", "ui.attendance", "close ${course.key}", mapOf("course" to course.key))
            }
        }
    }
}

private fun List<AttendanceCourse>.of(kind: Kind) = when (kind) {
    Kind.All -> this
    Kind.Theory -> filter { !it.isLab }
    Kind.Lab -> filter { it.isLab }
}

/** One page of the pager: a card per course, then the data's age. */
@Composable
private fun CourseList(courses: List<AttendanceCourse>, state: LazyListState, outlook: Map<String, AttendancePlan>, onOpen: (String) -> Unit, modifier: Modifier) {
    val scope = rememberCoroutineScope()
    val insights = Settings.current.calculatedInsights
    val showSkip = Settings.current.effectiveSkipAdvice()
    LazyColumn(
        modifier.fillMaxSize(),
        state,
        contentPadding = PaddingValues(
            start = Space.sm,
            top = Space.xs,
            end = Space.sm,
            bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg,
        ),
        verticalArrangement = Arrangement.spacedBy(Space.md),
    ) {
        items(courses, key = { it.key }) { course ->
            CourseCard(
                course,
                if (insights) outlook[course.key] else null,
                insights,
                showSkip,
                onClick = {
                    onOpen(course.key)
                    scope.launch {
                        flow("attendance.open_course") { id ->
                            Log.info(
                                "ui.attendance",
                                "open ${course.key}",
                                id,
                                mapOf("course" to course.key, "standing" to course.standing.name, "total" to "${course.total}"),
                            )
                        }
                    }
                },
                Modifier.animateItem(placementSpec = null),
            )
        }
        if (!insights) item("insights.hint") { InsightsHint(Modifier.animateItem(placementSpec = null)) }
        item("updated") { UpdatedFooter() }
    }
}
