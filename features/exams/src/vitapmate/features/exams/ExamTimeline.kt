package vitapmate.features.exams

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import vitapmate.core.ExamGroup
import vitapmate.core.ScheduledPaper
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.SectionCard
import vitapmate.ui.SectionHeader
import vitapmate.ui.Space
import vitapmate.ui.UpdatedFooter

private val ShapeSolo = RoundedCornerShape(16.dp)
private val ShapeTop = RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp, bottomEnd = 4.dp, bottomStart = 4.dp)
private val ShapeMid = RoundedCornerShape(4.dp)
private val ShapeBottom = RoundedCornerShape(topStart = 4.dp, topEnd = 4.dp, bottomEnd = 16.dp, bottomStart = 16.dp)

private fun joinedShape(above: Boolean, below: Boolean) = when {
    above && below -> ShapeMid
    above -> ShapeBottom
    below -> ShapeTop
    else -> ShapeSolo
}

private sealed interface Line {
    val key: String

    data class Header(val day: Int, val count: Int) : Line { override val key = "day.$day" }
    data class Gap(val day: Int, val days: Int) : Line { override val key = "gap.$day" }
    data class Paper(val paper: ScheduledPaper, val next: Boolean) : Line { override val key = "paper.${paper.key}" }
}

private fun lines(papers: List<ScheduledPaper>, today: Int, done: Set<ScheduledPaper>, showGaps: Boolean): List<Line> {
    val next = papers.firstOrNull { it.day != null && it !in done }
    val days = papers.mapNotNull { it.day }.distinct().sorted()
    val out = mutableListOf<Line>()
    days.forEachIndexed { i, day ->
        if (day >= today) {
            val prev = days.getOrNull(i - 1)
            if (showGaps && prev != null && prev >= today && day - prev > 1) out += Line.Gap(day, day - prev - 1)
            out += Line.Header(day, papers.count { it.day == day })
        }
        papers.filter { it.day == day }.forEach { out += Line.Paper(it, it == next) }
    }
    return out
}

@Composable
internal fun ExamTimeline(
    group: ExamGroup,
    state: LazyListState,
    today: Int,
    minute: Int,
    done: Set<ScheduledPaper>,
    expanded: List<String>,
    showGaps: Boolean = true,
    onToggle: (ScheduledPaper) -> Unit,
    modifier: Modifier = Modifier,
) {
    val lines = remember(group.papers, today, done, showGaps) { lines(group.papers, today, done, showGaps) }
    val undated = remember(group.papers) { group.papers.filter { it.day == null } }
    LazyColumn(
        modifier.fillMaxSize(),
        state,
        contentPadding = PaddingValues(
            start = Space.sm,
            top = Space.xs,
            end = Space.sm,
            bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg,
        ),
    ) {
        val folded = lines.map { it is Line.Paper && it.paper in done && "${group.name}/${it.paper.key}" !in expanded }
        itemsIndexed(lines, key = { _, l -> l.key }) { i, line ->
            val joinedAbove = folded[i] && folded.getOrElse(i - 1) { false }
            val joinedBelow = folded[i] && folded.getOrElse(i + 1) { false }
            val item = Modifier.animateItem().padding(top = if (i == 0) 0.dp else if (joinedAbove) 2.dp else Space.sm)
            when (line) {
                is Line.Header -> DayHeader(line.day, today, line.count, item)
                is Line.Gap -> GapRow(line.days, item)
                is Line.Paper -> {
                    val paper = line.paper
                    val written = paper in done
                    ExamCard(
                        paper,
                        today,
                        minute,
                        written,
                        line.next,
                        open = !written || "${group.name}/${paper.key}" in expanded,
                        onToggle = { onToggle(paper) },
                        item.testTag("exams.paper.${group.name.tagKey()}.${paper.key}"),
                        shape = joinedShape(joinedAbove, joinedBelow),
                    )
                }
            }
        }
        if (undated.isNotEmpty()) {
            item("undated") {
                Column(Modifier.animateItem().padding(top = Space.sm).testTag("exams.undated")) {
                    SectionHeader("Date not announced", trailing = { Text("${undated.size} ${if (undated.size == 1) "course" else "courses"}") })
                    SectionCard {
                        undated.forEachIndexed { i, paper ->
                            if (i > 0) HorizontalDivider(Modifier.padding(vertical = Space.md), color = MaterialTheme.colorScheme.outlineVariant)
                            CourseLine(paper)
                        }
                    }
                }
            }
        }
        item("updated") {
            Spacer(Modifier.height(Space.xs + Space.sm))
            UpdatedFooter()
        }
    }
}
