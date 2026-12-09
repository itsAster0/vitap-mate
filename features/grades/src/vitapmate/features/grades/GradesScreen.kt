package vitapmate.features.grades

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.Calculator
import com.composables.icons.lucide.GraduationCap
import com.composables.icons.lucide.History
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.core.GradeHistory
import vitapmate.core.Grades
import vitapmate.core.PageId
import vitapmate.core.Semester
import vitapmate.data.PageState
import vitapmate.data.SemesterChoice
import vitapmate.ui.SemesterPicker
import vitapmate.data.Settings
import vitapmate.data.rememberPage
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.observability.logAction
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.ScrollToTopOnReselect
import vitapmate.ui.Space
import vitapmate.ui.rememberSyncedPager

private enum class View { Semester, History, Planner }

/**
 * Default semester for Grades View: the second-to-last semester chronologically (index 1 in
 * VTOP's newest-first list), falling back to the only semester when there is just one.
 */
internal fun defaultGradesSemester(semesters: List<Semester>, selected: String?): String =
    (semesters.getOrNull(1) ?: semesters.firstOrNull())?.id ?: selected.orEmpty()

@Composable
fun GradesScreen() {
    val history = rememberPage<GradeHistory>(PageId.GradeHistory)
    val scope = rememberCoroutineScope()
    val semesters = SemesterChoice.semesters?.items.orEmpty()
    val defaultSemester = defaultGradesSemester(semesters, SemesterChoice.selected)
    var view by rememberSaveable { mutableStateOf(View.Semester) }
    var viewed by remember(SemesterChoice.selected) { mutableStateOf("") }
    val activeSemester = viewed.ifEmpty { defaultSemester }
    var expanded by rememberSaveable { mutableStateOf(listOf<String>()) }
    var historyOpen by rememberSaveable { mutableStateOf(listOf<String>()) }
    var filter by rememberSaveable { mutableStateOf<String?>(null) }
    var shown by remember { mutableStateOf<Grades?>(null) }
    val details = remember { Details() }
    val planner = remember { Planner() }
    val insights = Settings.current.calculatedInsights
    val views = remember(insights) { if (insights) View.entries else listOf(View.Semester, View.History) }
    val activeView = if (view in views) view else View.Semester
    LaunchedEffect(views, view) {
        if (view !in views) view = View.Semester
    }
    val pager = rememberSyncedPager(views, activeView) { to ->
        view = to
        flow("grades.view") { id -> Log.info("ui.grades", "view ${to.name.lowercase()} (swipe)", id, mapOf("view" to to.name.lowercase(), "by" to "swipe")) }
    }
    val lists = View.entries.map { rememberLazyListState() }
    ScrollToTopOnReselect(lists[views[pager.currentPage.coerceIn(0, views.lastIndex)].ordinal])
    val historyData = (history.state as? PageState.Ready)?.data
    LaunchedEffect(activeView, activeSemester, shown, expanded, filter, historyData, planner.rows.size) {
        StateRegistry.report(
            "ui.grades",
            mapOf(
                "view" to activeView.name.lowercase(),
                "semester" to shown?.semesterId,
                "viewed" to activeSemester,
                "courses" to shown?.courses?.size,
                "expanded" to expanded,
                "details" to details.loaded.keys.toList(),
                "historyCourses" to historyData?.courseCount,
                "sessions" to historyData?.sessions?.size,
                "filter" to filter,
                "planRows" to planner.rows.size,
            ),
        )
    }
    Column(Modifier.fillMaxSize()) {
        // Only the Semester view is per semester, so a pick shows it.
        SemesterPicker(activeSemester.ifEmpty { shown?.semesterId.orEmpty() }, "grades") { id ->
            viewed = id
            view = View.Semester
            scope.launch { pager.animateScrollToPage(views.indexOf(View.Semester)) }
        }
        ConnectedChoice(
            views,
            views[pager.targetPage.coerceIn(0, views.lastIndex)],
            onSelect = { to ->
                view = to
                scope.launch { pager.animateScrollToPage(views.indexOf(to)) }
                scope.logAction("grades.view", "ui.grades", "view ${to.name.lowercase()}", mapOf("view" to to.name.lowercase(), "by" to "tap"))
            },
            tag = "grades.view",
            position = { pager.currentPage + pager.currentPageOffsetFraction },
            key = { it.name.lowercase() },
            label = { it.name },
            icon = {
                when (it) {
                    View.Semester -> Lucide.GraduationCap
                    View.History -> Lucide.History
                    View.Planner -> Lucide.Calculator
                }
            },
            modifier = Modifier.padding(start = Space.sm, top = Space.xs, end = Space.sm, bottom = Space.xs),
            labelOnSelected = true,
        )
        HorizontalPager(pager, Modifier.weight(1f).testTag("grades.pager"), key = { views[it].name }) { i ->
            val current = views[i]
            when (current) {
                View.Semester -> SemesterView(
                    activeSemester,
                    history = historyData,
                    details = details,
                    expanded = expanded,
                    onToggle = { key ->
                        val open = key !in expanded
                        expanded = if (open) expanded + key else expanded - key
                        scope.launch {
                            val what = if (open) "expand" else "collapse"
                            flow("grades.$what") { id -> Log.info("ui.grades", "$what $key", id, mapOf("course" to key)) }
                        }
                    },
                    list = lists[current.ordinal],
                    shown = { shown = it },
                )
                View.History -> HistoryView(
                    history,
                    filter,
                    onFilter = { to ->
                        filter = to
                        scope.logAction("grades.filter", "ui.grades", "filter ${to ?: "all"}", mapOf("filter" to (to ?: "all")))
                    },
                    expanded = historyOpen,
                    onToggle = { key ->
                        val open = key !in historyOpen
                        historyOpen = if (open) historyOpen + key else historyOpen - key
                        scope.launch {
                            val what = if (open) "expand" else "collapse"
                            flow("grades.history.$what") { id -> Log.info("ui.grades", "history $what $key", id, mapOf("course" to key)) }
                        }
                    },
                    list = lists[current.ordinal],
                )
                View.Planner -> PlannerView(planner, historyData, lists[current.ordinal])
            }
        }
    }
}
