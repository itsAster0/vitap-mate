package vitapmate.features.attendance

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.dp
import kotlin.math.floor
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.core.AttendanceCourse
import vitapmate.core.AttendancePlan
import vitapmate.core.CourseOdPending
import vitapmate.core.attendanceThreshold
import vitapmate.data.AppCore
import vitapmate.data.attempt
import vitapmate.observability.flow
import vitapmate.ui.AppTheme
import vitapmate.ui.Space
import vitapmate.ui.Tone
import vitapmate.ui.connected
import vitapmate.ui.nums

@Composable
internal fun rememberOutlook(key: Any?): Map<String, AttendancePlan> {
    val outlook by produceState(emptyMap(), key) {
        value = withContext(Dispatchers.IO) {
            attempt { flow("attendance.outlook") { id -> AppCore.await().attendanceOutlook(id) } }.getOrDefault(emptyList())
        }.associate { it.key to it.plan }
    }
    return outlook
}

/** Classes marked OD pending that VTOP still shows absent, by course key. */
@Composable
internal fun rememberOdPending(key: Any?): Map<String, CourseOdPending> {
    val pending by produceState(emptyMap(), key) {
        value = withContext(Dispatchers.IO) {
            attempt { flow("attendance.od_pending") { id -> AppCore.await().odPending(id) } }.getOrDefault(emptyList())
        }.associateBy { it.key }
    }
    return pending
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun OutlookLine(course: AttendanceCourse, plan: AttendancePlan, showSkip: Boolean, tone: Tone, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val threshold = remember { attendanceThreshold() }
    val left = plan.upcoming + plan.unposted
    val must = plan.mustAttend
    val until = plan.until?.let { "left till $it" } ?: "left"
    val spare = when {
        !showSkip -> null
        must == null -> null to "short of $threshold%"
        !course.safe -> "$must" to "needed"
        else -> "${plan.canMiss}" to "to spare"
    }
    val best = "${floor(plan.bestPercent).toInt()}%"
    // Single-sentence TalkBack description for the outlook cells.
    val sentence = when {
        left > 0 -> listOfNotNull(
            "${plan.upcoming} $until",
            spare?.let { (n, what) -> listOfNotNull(n, what).joinToString(" ") },
            "$best max",
        ).joinToString("  ·  ")
        plan.until == null -> "No classes left this semester"
        else -> "No classes before ${plan.until}"
    }
    Row(
        modifier.fillMaxWidth().height(IntrinsicSize.Min).testTag("attendance.course.${course.key}.outlook").clearAndSetSemantics { contentDescription = sentence },
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (left == 0) {
            Cell(Modifier.weight(1f), AppTheme.shapes.large, scheme.surfaceContainer) {
                Text(sentence, style = MaterialTheme.typography.labelLarge.nums(), color = scheme.onSurfaceVariant, textAlign = TextAlign.Center)
            }
            return@Row
        }
        val count = if (spare != null) 3 else 2
        val outer = AppTheme.shapes.cornerRadius(16.dp)
        val inner = AppTheme.shapes.cornerRadius(6.dp)
        Cell(Modifier.weight(1.35f), connected(0, count, outer, inner), scheme.surfaceContainer) {
            Value(AnnotatedString("${plan.upcoming}"), scheme.onSurface)
            Key(until, scheme.onSurfaceVariant)
        }
        spare?.let { (n, what) ->
            val alert = n == null
            Cell(Modifier.weight(1f), connected(1, count, outer, inner), if (alert) tone.subtle else scheme.surfaceContainer) {
                if (alert) Value(AnnotatedString(what), tone.onSubtle, MaterialTheme.typography.labelLargeEmphasized)
                else {
                    Value(AnnotatedString(n), scheme.onSurface)
                    Key(what, scheme.onSurfaceVariant)
                }
            }
        }
        Cell(Modifier.weight(1f), connected(count - 1, count, outer, inner), scheme.surfaceContainer) {
            Value(AnnotatedString(best), scheme.onSurface)
            Key("max", scheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun Cell(modifier: Modifier, shape: Shape, fill: Color, content: @Composable ColumnScope.() -> Unit) = Column(
    modifier.fillMaxHeight().background(fill, shape).padding(horizontal = Space.xs, vertical = Space.sm),
    verticalArrangement = Arrangement.Center,
    horizontalAlignment = Alignment.CenterHorizontally,
    content = content,
)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Value(text: AnnotatedString, color: Color, style: TextStyle = MaterialTheme.typography.titleSmallEmphasized.copy(fontWeight = FontWeight.Bold)) =
    Text(text, style = style.nums(), color = color, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)

@Composable
private fun Key(text: String, color: Color) =
    Text(text, style = MaterialTheme.typography.labelSmall, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
