package vitapmate.features.grades

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import vitapmate.core.GradeCourse
import vitapmate.core.GradeCutoff
import vitapmate.core.GradeDetails
import vitapmate.core.GradeMark
import vitapmate.data.Settings
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.ProgressBar
import vitapmate.ui.Skeleton
import vitapmate.ui.Space
import vitapmate.ui.nums
import vitapmate.ui.labelMediumSemiBold
import vitapmate.ui.tone

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun GradeDetailsPanel(course: GradeCourse, details: GradeDetails?, loading: Boolean, failed: Boolean, onRefresh: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth().padding(top = Space.md).testTag("grades.course.${course.courseId}.details")) {
        HorizontalDivider(color = scheme.outlineVariant)
        if (details == null) {
            if (loading || !failed) {
                Column(Modifier.padding(top = Space.md), verticalArrangement = Arrangement.spacedBy(Space.sm)) {
                    Skeleton(height = 28.dp, radius = 8.dp)
                    Skeleton(height = 44.dp, radius = 8.dp)
                    Skeleton(height = 44.dp, radius = 8.dp)
                }
            } else {
                Row(Modifier.fillMaxWidth().padding(top = Space.md), verticalAlignment = Alignment.CenterVertically) {
                    Text("Couldn't load the breakdown", Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
                    Button(onRefresh, Modifier.testTag("grades.course.${course.courseId}.retry"), variant = ButtonVariant.Ghost) { Text("Try again") }
                }
            }
            return@Column
        }
        if (details.cutoffs.isNotEmpty()) {
            Label(listOf("Grade cut-offs", course.gradingType).filter { it.isNotBlank() }.joinToString(" · "), Modifier.padding(top = Space.md, bottom = Space.sm))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                details.cutoffs.forEach { Cutoff(it, achieved = it.grade == course.grade) }
            }
        }
        val insights = Settings.current.calculatedInsights
        if (!insights && details.grandTotal.isNotEmpty() && details.sections.size > 1) {
            Row(Modifier.fillMaxWidth().padding(top = Space.md), verticalAlignment = Alignment.CenterVertically) {
                Label("Grand total", Modifier.weight(1f))
                Text(details.grandTotal, style = MaterialTheme.typography.labelMediumSemiBold.nums())
            }
        }
        details.sections.forEach { section ->
            Row(Modifier.fillMaxWidth().padding(top = Space.lg, bottom = Space.xs), verticalAlignment = Alignment.CenterVertically) {
                Label(section.title, Modifier.weight(1f))
                if (insights && section.total.isNotEmpty()) {
                    Text("${section.total} weighted", style = MaterialTheme.typography.labelMediumSemiBold.nums())
                } else if (!insights && details.sections.size == 1 && details.grandTotal.isNotEmpty()) {
                    Text("Total ${details.grandTotal}", style = MaterialTheme.typography.labelMediumSemiBold.nums())
                }
            }
            section.marks.forEachIndexed { i, mark ->
                if (i > 0) HorizontalDivider(color = scheme.outlineVariant.copy(alpha = 0.6f))
                MarkRow(mark, insights)
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = Space.xs), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
            Button(
                if (!loading) onRefresh else null,
                Modifier.testTag("grades.course.${course.courseId}.refresh"),
                variant = ButtonVariant.Ghost,
            ) {
                if (loading) LoadingIndicator(Modifier.size(18.dp)) else Icon(Lucide.RefreshCw, null, Modifier.size(16.dp))
                Text("Refresh")
            }
        }
    }
}

@Composable
private fun Label(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier, style = MaterialTheme.typography.labelMediumSemiBold, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
private fun Cutoff(cutoff: GradeCutoff, achieved: Boolean) {
    val scheme = MaterialTheme.colorScheme
    val tone = gradeTone(cutoff.grade)
    val shape = RoundedCornerShape(AppTheme.shapes.cornerRadius(if (achieved) 15.dp else 10.dp))
    Box(
        Modifier
            .background(if (achieved) tone.subtle else Color.Transparent, shape)
            .border(BorderStroke(1.dp, if (achieved) tone.base else scheme.outlineVariant), shape)
            .padding(horizontal = 10.dp, vertical = 5.dp)
            .testTag("grades.cutoff.${cutoff.grade}"),
    ) {
        Text(
            buildAnnotatedString {
                withStyle(SpanStyle(fontWeight = FontWeight.Bold, color = if (achieved) tone.onSubtle else scheme.onSurface)) { append("${cutoff.grade} ") }
                withStyle(SpanStyle(color = if (achieved) tone.onSubtle else scheme.onSurfaceVariant)) { append(cutoff.range) }
            },
            style = MaterialTheme.typography.labelMedium.nums(),
        )
    }
}

@Composable
private fun MarkRow(mark: GradeMark, insights: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth().padding(vertical = Space.sm)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(mark.title, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.width(Space.sm))
            Text(
                buildAnnotatedString {
                    append(mark.scored.ifEmpty { "–" })
                    withStyle(SpanStyle(color = scheme.onSurfaceVariant)) { append(" / ${mark.max}") }
                },
                style = MaterialTheme.typography.titleSmall.nums(),
            )
        }
        Spacer(Modifier.height(6.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (insights) {
                ProgressBar(((mark.percent ?: 0.0) / 100).toFloat(), mark.band.tone().base, Modifier.weight(1f), height = 8.dp)
                Spacer(Modifier.width(Space.md))
            }
            Text("${mark.weighted.ifEmpty { "–" }} of ${mark.weightage}", style = MaterialTheme.typography.labelMedium.nums(), color = scheme.onSurfaceVariant)
        }
    }
}
