package vitapmate.features.grades

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import vitapmate.domain.GradeHistory
import vitapmate.ui.AppTheme
import vitapmate.ui.Space
import vitapmate.ui.nums
import vitapmate.ui.labelMediumSemiBold
import vitapmate.ui.Corners

/**
 * VTOP's CGPA front and centre, credits earned and registered as two tiles under it and the grade
 * mix; the GPA by session in a block attached below.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun CgpaCard(history: GradeHistory, insights: Boolean = true, modifier: Modifier = Modifier) {
    val muted = AppTheme.tones.accentTone.onSubtle
    val label = MaterialTheme.typography.labelMediumSemiBold
    val trend = if (insights) history.sessions.mapNotNull { s -> s.gpa?.let { s.short to it } } else emptyList()
    val blocks = if (trend.size >= 2) 2 else 1
    Column(modifier.fillMaxWidth().testTag("grades.cgpa"), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        AccentBlock(Modifier.fillMaxWidth(), attached(0, blocks)) {
            val who = listOf(history.name, history.regNo).filter { it.isNotBlank() }.joinToString(" · ")
            if (who.isNotEmpty()) {
                Text(who, style = label, color = muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Spacer(Modifier.height(Space.md))
            }
            Text("CGPA", style = label, color = muted)
            val big = MaterialTheme.typography.displayLargeEmphasized.nums(fontSize = 68.sp, lineHeight = 72.sp)
            val cgpa = history.cgpa.toDoubleOrNull()
            if (cgpa == null) Text(history.cgpa.ifEmpty { "—" }, style = big)
            else CountUp(cgpa, big, Modifier.testTag("grades.cgpa.value"))
            Spacer(Modifier.height(Space.md))
            Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                Stat("Credits earned", history.creditsEarned, Modifier.weight(1f))
                Stat("Registered", history.creditsRegistered, Modifier.weight(1f))
            }
            if (history.mix.isNotEmpty()) {
                Spacer(Modifier.height(Space.lg))
                GradeMix(history.mix)
            }
        }
        if (blocks == 2) {
            AccentBlock(Modifier.fillMaxWidth(), attached(1, blocks)) {
                Text("GPA by semester", style = label, color = muted)
                Spacer(Modifier.height(Space.sm))
                GpaTrend(trend)
            }
        }
    }
}

/** A credits figure over its label, on a tile a shade off the accent block. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Stat(label: String, value: String, modifier: Modifier) {
    Column(modifier.background(MaterialTheme.colorScheme.surface.copy(alpha = 0.35f), Corners.tile).padding(horizontal = Space.md, vertical = 10.dp)) {
        Text(value.ifEmpty { "–" }, style = MaterialTheme.typography.titleLargeEmphasized.nums())
        Text(label, style = MaterialTheme.typography.labelMediumSemiBold, color = AppTheme.tones.accentTone.onSubtle)
    }
}
