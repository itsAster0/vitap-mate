package vitapmate.features.grades

import vitapmate.domain.PageId
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.School
import kotlinx.coroutines.launch
import vitapmate.domain.GradeHistory
import vitapmate.domain.Grades
import vitapmate.domain.semesterSummary
import vitapmate.data.PageState
import vitapmate.data.Settings
import vitapmate.data.rememberPage
import vitapmate.observability.Log
import vitapmate.ui.EmptyView
import vitapmate.ui.InsightsHint
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.PageScaffold
import vitapmate.ui.Space
import vitapmate.ui.UpdatedFooter

/**
 * One semester's grades (`page.grades`, cached per semester): [viewed], or with none the picked
 * semester's, falling back to the one before while the picked one has none yet (as Flutter opens
 * the page; [GradesScreen]'s semester line picks another). The summary's GPA takes credits from
 * [history].
 * A card expands in place to its breakdown ([Details]). [shown] reports the semester on screen.
 */
@Composable
internal fun SemesterView(
    viewed: String,
    history: GradeHistory?,
    details: Details,
    expanded: List<String>,
    onToggle: (String) -> Unit,
    list: LazyListState,
    shown: (Grades?) -> Unit,
) {
    val semester = viewed
    val page = rememberPage(PageId.GRADES, { core, flow -> core.cachedGrades(flow, semester) }, item = semester)
    val scope = rememberCoroutineScope()
    val data = (page.state as? PageState.Ready)?.data
    LaunchedEffect(data) { shown(data) }
    Column(Modifier.fillMaxSize()) {
        PageScaffold(
            page.state,
            { page.refresh("pull") },
            isEmpty = { it.courses.isEmpty() },
            empty = { EmptyView(Lucide.School, "No grades for this semester", Modifier.testTag("grades.empty")) },
            modifier = Modifier.weight(1f),
        ) { grades ->
            val insights = Settings.calculatedInsights
            val summary = if (insights) remember(grades, history) { semesterSummary(grades.courses, history) } else null
            LazyColumn(
                Modifier.fillMaxSize().testTag("grades.list.semester"),
                list,
                contentPadding = PaddingValues(
                    start = Space.sm,
                    top = Space.xs,
                    end = Space.sm,
                    bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg,
                ),
                // Course cards sit 3 dp apart as one segmented run.
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                if (!insights) item("insights.hint") { InsightsHint(Modifier.animateItem().padding(bottom = Space.sm)) }
                if (summary != null) {
                    item("summary") {
                        SemesterSummaryCard(grades.courses, summary, onCourse = { i -> scope.launch { list.animateScrollToItem(i + 1) } }, Modifier.animateItem().padding(bottom = Space.sm))
                    }
                }
                itemsIndexed(grades.courses, key = { _, c -> c.courseId.ifEmpty { c.code } }) { i, course ->
                    val key = "${grades.semesterId}/${course.courseId}"
                    val open = key in expanded
                    LaunchedEffect(open) { if (open) details.open(grades.semesterId, course.courseId) }
                    GradeCard(
                        course,
                        open,
                        details.loaded[key],
                        key in details.loading,
                        key in details.failed,
                        onToggle = { onToggle(key) },
                        onRefresh = { scope.launch { details.refresh(grades.semesterId, course.courseId) } },
                        Modifier.animateItem(),
                        shape = segment(i, grades.courses.size),
                    )
                }
                item("updated") { UpdatedFooter() }
            }
        }
    }
}
