package vitapmate.features.exams

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.CalendarX
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.core.PageId
import vitapmate.core.examPaperDone
import vitapmate.data.Settings
import vitapmate.data.clockMs
import vitapmate.data.istDay
import vitapmate.data.istMinute
import vitapmate.data.rememberPage
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.observability.logAction
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.EmptyView
import vitapmate.ui.PageScaffold
import vitapmate.ui.Pips
import vitapmate.ui.ScrollToTopOnReselect
import vitapmate.ui.Space
import vitapmate.ui.nums
import vitapmate.ui.rememberNow
import vitapmate.ui.rememberSyncedPager
import vitapmate.data.SemesterChoice
import vitapmate.ui.SemesterPicker

/**
 * Exams: the saved schedule first, then VTOP (`page.exams`, log src `ui.exams`). With several
 * exams, CAT-I / CAT-II / FAT over a pager (swipe or tap), opening on the next one; each page is
 * a [ExamTimeline]. A finished paper folds to one row and taps open again. Pull to fetch again;
 * tapping the tab again scrolls the visible list to the top.
 */
@Composable
fun ExamsScreen() {
    // A semester shown on this visit only (empty: the app's pick, also after a pick elsewhere).
    var viewed by remember(SemesterChoice.selected) { mutableStateOf("") }
    val page = rememberPage(PageId.EXAMS, { core, flow -> core.cachedExams(flow, viewed) }, item = viewed)
    val scope = rememberCoroutineScope()
    // The exam picked by name, so a refresh that adds one keeps the pick; null = Rust's `opens`.
    var picked by rememberSaveable { mutableStateOf<String?>(null) }
    // Finished papers opened again, by `<exam>/<key>`.
    var expanded by rememberSaveable { mutableStateOf(listOf<String>()) }
    val now by rememberNow()
    Column(Modifier.fillMaxSize()) {
        SemesterPicker(viewed.ifEmpty { SemesterChoice.selected.orEmpty() }, "exams") { id ->
            viewed = id.takeIf { it != SemesterChoice.selected }.orEmpty()
        }
        PageScaffold(
            page.state,
            { page.refresh("pull") },
            isEmpty = { it.groups.isEmpty() },
            empty = { EmptyView(Lucide.CalendarX, "No exam schedule yet", Modifier.testTag("exams.empty")) },
            modifier = Modifier.weight(1f),
        ) { data ->
            val groups = data.groups
            val today = istDay(now)
            val minute = istMinute(now)
            // Rust's rule for a written paper, once a tick.
            val done = remember(data, now) { groups.flatMap { it.papers }.filter { examPaperDone(it, clockMs()) }.toSet() }
            val start = groups.indexOfFirst { it.name == picked }.takeIf { it >= 0 } ?: data.opens.coerceIn(0, groups.lastIndex)
            // A swipe that lands on another exam picks it.
            val pager = rememberSyncedPager(groups.map { it.name }, groups[start].name) { name ->
                picked = name
                flow("exams.filter") { id -> Log.info("ui.exams", "exam $name (swipe)", id, mapOf("exam" to name, "by" to "swipe")) }
            }
            val lists = remember(groups.size) { List(groups.size) { LazyListState() } }
            ScrollToTopOnReselect(lists[pager.currentPage.coerceIn(0, groups.lastIndex)])
            val group = groups[pager.settledPage.coerceIn(0, groups.lastIndex)]
            LaunchedEffect(data, group, expanded, done) {
                StateRegistry.report(
                    "ui.exams",
                    mapOf(
                        "exam" to group.name,
                        "exams" to groups.map { it.name },
                        "papers" to groups.sumOf { it.papers.size },
                        "shown" to group.papers.size,
                        "ahead" to group.papers.count { it !in done },
                        "undated" to group.papers.count { it.day == null },
                        "next" to group.papers.firstOrNull { it !in done }?.key,
                        "expanded" to expanded,
                    ),
                )
            }
            Column(Modifier.fillMaxSize()) {
                if (groups.size > 1) {
                    ConnectedChoice(
                        groups.map { it.name },
                        groups[pager.targetPage.coerceIn(0, groups.lastIndex)].name,
                        onSelect = { name ->
                            picked = name
                            scope.launch { pager.animateScrollToPage(groups.indexOfFirst { it.name == name }) }
                            scope.logAction("exams.filter", "ui.exams", "exam $name", mapOf("exam" to name, "by" to "tap"))
                        },
                        tag = "exams.filter",
                        position = { pager.currentPage + pager.currentPageOffsetFraction },
                        key = { it.tagKey() },
                        label = { it },
                        modifier = Modifier.padding(start = Space.sm, top = Space.xs, end = Space.sm, bottom = Space.sm),
                    )
                }
                // How far through the shown exam: one segment per dated paper, written ones filled.
                val insights = Settings.current.calculatedInsights
                val shown = groups[pager.targetPage.coerceIn(0, groups.lastIndex)].papers.filter { it.day != null }
                if (insights && shown.isNotEmpty()) {
                    val written = shown.count { it in done }
                    Column(Modifier.padding(start = Space.lg, end = Space.lg, bottom = Space.sm).testTag("exams.progress")) {
                        Text(
                            "${shown.size - written} to go · $written written",
                            style = MaterialTheme.typography.labelLarge.nums(),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Pips(written, shown.size, Modifier.padding(top = Space.xs))
                    }
                }
                HorizontalPager(pager, Modifier.weight(1f).testTag("exams.pager"), key = { groups[it].name }) { i ->
                    val g = groups[i]
                    ExamTimeline(
                        g,
                        lists[i],
                        today,
                        minute,
                        done,
                        expanded,
                        showGaps = insights,
                        onToggle = { paper ->
                            val id = "${g.name}/${paper.key}"
                            val open = id !in expanded
                            expanded = if (open) expanded + id else expanded - id
                            scope.launch {
                                val what = if (open) "expand" else "collapse"
                                flow("exams.$what") { f -> Log.info("ui.exams", "$what ${paper.key}", f, mapOf("exam" to g.name, "paper" to paper.key)) }
                            }
                        },
                        Modifier.testTag("exams.list.${g.name.tagKey()}"),
                    )
                }
            }
        }
    }
}

/** "CAT-II" → "cat-ii", for test tags. */
internal fun String.tagKey() = lowercase().replace(' ', '-')
