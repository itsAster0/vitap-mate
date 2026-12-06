package vitapmate.features.grades

import vitapmate.ui.rememberHaptics
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.FileX
import com.composables.icons.lucide.Lucide
import vitapmate.core.GradeHistory
import vitapmate.data.PageHandle
import vitapmate.data.Settings
import vitapmate.ui.AppTheme
import vitapmate.ui.ChoiceChip
import vitapmate.ui.EmptyView
import vitapmate.ui.InsightsHint
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.PageScaffold
import vitapmate.ui.SectionHeader
import vitapmate.ui.Space
import vitapmate.ui.UpdatedFooter
import vitapmate.ui.nums

@Composable
internal fun HistoryView(
    page: PageHandle<GradeHistory>,
    filter: String?,
    onFilter: (String?) -> Unit,
    expanded: List<String>,
    onToggle: (String) -> Unit,
    list: LazyListState,
) {
    PageScaffold(
        page.state,
        { page.refresh("pull") },
        isEmpty = { false },
        empty = {},
    ) { history ->
        val insights = Settings.current.calculatedInsights
        val sessions = history.sessions.mapNotNull { session ->
            val courses = if (filter == null) session.courses else session.courses.filter { it.grade == filter }
            if (courses.isEmpty()) null else session to courses
        }
        LazyColumn(
            Modifier.fillMaxSize().testTag("grades.list.history"),
            list,
            contentPadding = PaddingValues(
                start = Space.sm,
                top = Space.xs,
                end = Space.sm,
                bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg,
            ),
            verticalArrangement = Arrangement.spacedBy(3.dp),
        ) {
            item("cgpa") { CgpaCard(history, insights) }
            if (!insights) item("insights.hint") { InsightsHint(Modifier.padding(vertical = Space.sm)) }
            if (history.courseCount > 0) {
                item("courses") {
                    SectionHeader("Courses", trailing = { Text("${sessions.sumOf { it.second.size }} of ${history.courseCount}") })
                }
                item("filters") {
                    val haptics = rememberHaptics()
                    LazyRow(Modifier.testTag("grades.filter"), horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                        item("all") {
                            ChoiceChip(
                                selected = filter == null,
                                onClick = { haptics.tick(); onFilter(null) },
                                label = "All",
                                modifier = Modifier.testTag("grades.filter.all"),
                            )
                        }
                        items(history.filters, key = { it.grade }) { count ->
                            ChoiceChip(
                                selected = filter == count.grade,
                                onClick = { haptics.tick(); onFilter(if (filter == count.grade) null else count.grade) },
                                label = "${count.grade}  ${count.count}",
                                modifier = Modifier.testTag("grades.filter.${count.grade}"),
                            )
                        }
                    }
                }
            }
            if (sessions.isEmpty()) {
                item("none") { EmptyView(Lucide.FileX, "No courses yet", Modifier.testTag("grades.history.empty")) }
            }
            sessions.forEach { (session, courses) ->
                item("session.${session.month}") {
                    SectionHeader(session.label, Modifier.animateItem(), trailing = if (insights) session.gpa?.let { gpa ->
                        {
                            Text(
                                "GPA ${gpa.fixed2()}",
                                Modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh, RoundedCornerShape(AppTheme.shapes.cornerRadius(11.dp))).padding(horizontal = 10.dp, vertical = 3.dp),
                                style = MaterialTheme.typography.labelMediumEmphasized.nums(),
                                color = MaterialTheme.colorScheme.onSurface,
                            )
                        }
                    } else null)
                }
                itemsIndexed(courses, key = { _, c -> c.key }) { i, course ->
                    HistoryCourseCard(course, course.key in expanded, { onToggle(course.key) }, Modifier.animateItem(), segment(i, courses.size))
                }
            }
            item("updated") { UpdatedFooter() }
        }
    }
}
