package vitapmate.features.attendance

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Flame
import com.composables.icons.lucide.Lucide
import vitapmate.domain.AttendanceDetail
import vitapmate.ui.AppTheme
import vitapmate.ui.SectionCard
import vitapmate.ui.Space
import vitapmate.ui.Tone
import vitapmate.ui.connected
import vitapmate.ui.formatDay
import vitapmate.ui.nums

/**
 * The history at a glance: one bar split into present / on duty / absent (it springs in), the
 * counts in their tones, and under a hairline "5 in a row · last missed 3 Oct" (or "never missed"). Classes not
 * posted yet are left out; Rust counts them.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun Insights(detail: AttendanceDetail) {
    val tones = AppTheme.tones
    val present = detail.present
    val onDuty = detail.onDuty
    val absent = detail.absent
    val streak = detail.streak
    val note = listOfNotNull(
        "$streak in a row".takeIf { streak >= 3 },
        detail.lastMissed?.let { "last missed ${formatDay(it, "d MMM")}" } ?: "never missed",
    ).joinToString(" · ").replaceFirstChar { it.uppercase() }
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { shown = true }
    val grow by animateFloatAsState(if (shown) 1f else 0f, MaterialTheme.motionScheme.slowSpatialSpec())
    SectionCard(Modifier.fillMaxWidth().testTag("attendance.detail.insights"), shape = MaterialTheme.shapes.extraLargeIncreased) {
        val parts = listOf(present to tones.success.base, onDuty to tones.accentTone.base, absent to tones.danger.base).filter { it.first > 0 }
        Box(Modifier.fillMaxWidth().height(18.dp)) {
            Row(Modifier.fillMaxWidth(grow.coerceIn(0.01f, 1f)).fillMaxHeight(), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                parts.forEachIndexed { i, (count, color) ->
                    Box(Modifier.weight(count.toFloat()).fillMaxHeight().background(color, connected(i, parts.size, 9.dp, 4.dp)))
                }
            }
        }
        Row(Modifier.padding(top = Space.md)) {
            Counts(Modifier.weight(1f), present to "present" to tones.success, onDuty to "on duty" to tones.accentTone)
            Counts(Modifier, absent to "absent" to tones.danger)
        }
        HorizontalDivider(Modifier.padding(top = Space.md), color = MaterialTheme.colorScheme.outlineVariant)
        Row(Modifier.padding(top = Space.md), verticalAlignment = Alignment.CenterVertically) {
            Icon(Lucide.Flame, null, Modifier.size(16.dp), tint = tones.success.base)
            Text(
                buildAnnotatedString {
                    val bold = if (streak >= 3) "$streak in a row".length else 0
                    withStyle(SpanStyle(fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.onSurface)) { append(note.take(bold)) }
                    append(note.drop(bold))
                },
                Modifier.padding(start = Space.sm),
                style = MaterialTheme.typography.bodySmall.nums(),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** "12 present  ·  1 on duty", each number bold in its tone. */
@Composable
private fun Counts(modifier: Modifier, vararg parts: Pair<Pair<Int, String>, Tone>) = Text(
    buildAnnotatedString {
        parts.forEachIndexed { i, (part, tone) ->
            if (i > 0) append("  ·  ")
            withStyle(SpanStyle(fontWeight = FontWeight.Bold, color = tone.onSubtle)) { append("${part.first}") }
            append(" ${part.second}")
        }
    },
    modifier,
    style = MaterialTheme.typography.bodyMedium.nums(),
    color = MaterialTheme.colorScheme.onSurfaceVariant,
)
