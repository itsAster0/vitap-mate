package vitapmate.features.marks

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.User
import vitapmate.core.MarksCourse
import vitapmate.data.Settings
import vitapmate.ui.KindChip
import vitapmate.ui.RollingText
import vitapmate.ui.SectionCard
import vitapmate.ui.flashOnChange
import vitapmate.ui.Space
import vitapmate.ui.StatusChip
import vitapmate.ui.nums
import vitapmate.ui.tappable

/**
 * One course: name, kind and code; the weighted total so far large on the right with its share;
 * the [WeightBar]; the latest mark posted and the weightage still to come. Tapping toggles
 * [expanded]: faculty and slot, every assessment, and the total of their weighted marks.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun MarksCard(course: MarksCourse, expanded: Boolean, onToggle: () -> Unit, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val motion = MaterialTheme.motionScheme
    val insights = Settings.calculatedInsights
    val name = course.name.ifBlank { course.code }
    val latest = if (insights) course.latest?.let { course.assessments.getOrNull(it) } else null
    val assessed = course.maxWeighted > 0
    val chevron by animateFloatAsState(if (expanded) 180f else 0f, motion.defaultSpatialSpec())
    SectionCard(
        modifier.fillMaxWidth()
            // A refresh that brings new marks rings the card once and rolls the score.
            .flashOnChange(course.weighted to course.maxWeighted, MaterialTheme.shapes.large, course.band.tone().base)
            .tappable(onToggle, name, Role.Button, pressedScale = 0.99f)
            .testTag("marks.course.${course.key}")
            .semantics {
                stateDescription = if (expanded) "expanded" else "collapsed"
                contentDescription = listOfNotNull(
                    name,
                    if (insights) {
                        if (assessed) "${course.weighted.marks()} of ${course.maxWeighted.marks()}" else "no marks yet"
                    } else {
                        "${course.assessments.size} assessments"
                    },
                    latest?.let { "latest ${it.title} ${it.scoreLabel}" },
                ).joinToString(", ")
            },
    ) {
        Row(verticalAlignment = Alignment.Top) {
            Column(Modifier.weight(1f)) {
                Text(name, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Spacer(Modifier.height(Space.xs))
                Row(horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalAlignment = Alignment.CenterVertically) {
                    KindChip(course.isLab, project = course.isProject)
                    Text(course.code, style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant, maxLines = 1)
                }
            }
            if (insights) {
                Spacer(Modifier.width(Space.md))
                Column(horizontalAlignment = Alignment.End) {
                    Row {
                        val style = MaterialTheme.typography.headlineMediumEmphasized.nums()
                        RollingText(course.weighted.marks(), style = style)
                        RollingText(" / ${course.maxWeighted.marks()}", style = style, color = scheme.onSurfaceVariant)
                    }
                    course.percent?.let {
                        Spacer(Modifier.height(Space.xs))
                        StatusChip(it.percentLabel(), course.band.tone())
                    }
                }
            }
        }
        if (insights) WeightBar(course, Modifier.padding(vertical = Space.md))
        else Spacer(Modifier.height(Space.md))
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (insights) {
                if (latest != null) {
                    Icon(Lucide.Sparkles, null, Modifier.size(14.dp), tint = latest.band.tone().base)
                    Spacer(Modifier.width(Space.xs))
                    Text(
                        "${latest.title} · ${latest.scoreLabel}",
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.labelLarge.nums(),
                        color = scheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Text("No marks yet", Modifier.weight(1f), style = MaterialTheme.typography.labelLarge, color = scheme.onSurfaceVariant)
                }
                Text(
                    if (course.toCome > 0) "${course.toCome.marks()} to come" else "All assessed",
                    style = MaterialTheme.typography.labelMedium.nums(),
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                )
            } else {
                val count = course.assessments.size
                Text(
                    if (count == 0) "No marks yet" else "$count ${if (count == 1) "assessment" else "assessments"}",
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.labelLarge.nums(),
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                )
            }
            Spacer(Modifier.width(Space.xs))
            Icon(Lucide.ChevronDown, null, Modifier.size(16.dp).rotate(chevron), tint = scheme.onSurfaceVariant)
        }
        AnimatedVisibility(
            expanded,
            enter = expandVertically(motion.defaultSpatialSpec()) + fadeIn(motion.defaultEffectsSpec()),
            exit = shrinkVertically(motion.fastSpatialSpec()) + fadeOut(motion.fastEffectsSpec()),
        ) {
            Assessments(course, insights)
        }
    }
}

/** In an inset container: faculty and slot, a row per assessment, then their weighted total as a strip at the foot. */
@Composable
private fun Assessments(course: MarksCourse, insights: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.padding(top = Space.md).clip(MaterialTheme.shapes.large).background(scheme.surfaceContainerHigh)) {
        Column(Modifier.padding(start = Space.md, top = Space.md, end = Space.md)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Lucide.User, null, Modifier.size(14.dp), tint = scheme.onSurfaceVariant)
                Spacer(Modifier.width(Space.xs))
                Text(
                    listOf(course.faculty, course.slot).filter { it.isNotBlank() }.joinToString(" · "),
                    style = MaterialTheme.typography.labelLarge,
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            course.assessments.forEachIndexed { i, assessment ->
                if (i > 0) HorizontalDivider(color = scheme.outlineVariant.copy(alpha = 0.6f))
                AssessmentRow(assessment, latest = insights && i == course.latest, insights = insights, modifier = Modifier.testTag("marks.course.${course.key}.assessment.$i"))
            }
        }
        if (insights && course.assessments.isNotEmpty()) {
            Row(
                Modifier.fillMaxWidth().background(scheme.surfaceContainerHighest).padding(horizontal = Space.md, vertical = Space.md).testTag("marks.course.${course.key}.total"),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Total", Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                Text(
                    "${course.maxWeighted.marks()}% → ${course.weighted.marks()}",
                    style = MaterialTheme.typography.titleSmall.nums(),
                )
            }
        }
    }
}
