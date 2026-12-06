package vitapmate.features.timetable

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Ellipsis
import com.composables.icons.lucide.Flag
import com.composables.icons.lucide.FlaskConical
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Minus
import com.composables.icons.lucide.X
import vitapmate.core.ClassStatus
import vitapmate.core.DayClass
import vitapmate.ui.AppTheme
import vitapmate.ui.nums

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun DaySummary(classes: List<DayClass>, labFats: Set<DayClass>, isToday: Boolean, showPosted: Boolean = true) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val pending = scheme.surfaceContainerHighest
    val marks = classes.map { c ->
        if (c in labFats) Triple(tones.warning.base, Lucide.FlaskConical, scheme.surface) else when (c.posted) {
            null -> Triple(pending, Lucide.Ellipsis, scheme.onSurfaceVariant)
            ClassStatus.PRESENT -> Triple(tones.success.base, Lucide.Check, scheme.surface)
            ClassStatus.ON_DUTY -> Triple(tones.accent, Lucide.Flag, scheme.surface)
            ClassStatus.ABSENT -> Triple(tones.danger.base, Lucide.X, scheme.surface)
            ClassStatus.OTHER -> Triple(scheme.onSurfaceVariant, Lucide.Minus, scheme.surface)
        }
    }
    val graded = classes.filter { it !in labFats }.map { it.posted }
    fun count(s: ClassStatus?) = graded.count { it == s }
    val neutral = scheme.surfaceContainerHigh to scheme.onSurfaceVariant
    val legend = listOf(
        Triple(count(ClassStatus.PRESENT), "present", tones.success.let { it.subtle to it.onSubtle }),
        Triple(count(ClassStatus.ON_DUTY), "on duty", tones.accentTone.let { it.subtle to it.onSubtle }),
        Triple(count(ClassStatus.ABSENT), "absent", tones.danger.let { it.subtle to it.onSubtle }),
        Triple(labFats.size, if (labFats.size == 1) "Lab FAT" else "Lab FATs", tones.warning.let { it.subtle to it.onSubtle }),
        Triple(count(null), "not posted yet", neutral),
    ).filter { it.first > 0 }

    Card(
        Modifier.fillMaxWidth().testTag("timetable.summary"),
        shape = AppTheme.shapes.extraLargeIncreased,
        colors = CardDefaults.cardColors(containerColor = scheme.surfaceContainerLow),
    ) {
        Column(Modifier.padding(horizontal = 18.dp, vertical = 20.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (isToday) "Done\nfor today" else "Classes\ndone",
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.displaySmallEmphasized.copy(lineHeight = 1.04.em),
                )
                Box(Modifier.size(78.dp).background(scheme.surfaceContainerHigh, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        Text("${classes.size}", style = MaterialTheme.typography.headlineLargeEmphasized.nums(fontSize = 28.sp, fontWeight = FontWeight.ExtraBold, lineHeight = 1.em))
                        Text(if (classes.size == 1) "class" else "classes", style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant)
                    }
                }
            }
            if (showPosted && marks.isNotEmpty()) BoxWithConstraints(Modifier.padding(top = 16.dp, bottom = 14.dp)) {
                val gap = if (maxWidth / marks.size < 32.dp) 2.dp else 3.dp
                val icon = min(18.dp, maxWidth / marks.size - gap - 8.dp)
                Row(
                    Modifier.fillMaxWidth().clearAndSetSemantics {
                        contentDescription = classes.joinToString("; ") { c ->
                            "${c.slot.name}, ${if (c in labFats) "Lab FAT" else c.posted?.name?.lowercase()?.replace('_', ' ') ?: "not posted"}"
                        }
                    },
                    horizontalArrangement = Arrangement.spacedBy(gap),
                ) {
                    val outer = AppTheme.shapes.cornerRadius(23.dp)
                    val inner = AppTheme.shapes.cornerRadius(8.dp)
                    marks.forEachIndexed { i, (fill, glyph, tint) ->
                        val start = if (i == 0) outer else inner
                        val end = if (i == marks.lastIndex) outer else inner
                        Box(Modifier.weight(1f).height(46.dp).background(fill, RoundedCornerShape(start, end, end, start)), Alignment.Center) {
                            if (icon > 8.dp) Icon(glyph, null, Modifier.size(icon), tint = tint)
                        }
                    }
                }
            }
            if (showPosted) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for ((n, label, colors) in legend) {
                    Text(
                        buildAnnotatedString {
                            withStyle(SpanStyle(fontWeight = FontWeight.ExtraBold, fontSize = 14.sp)) { append("$n") }
                            append(" $label")
                        },
                        Modifier.background(colors.first, AppTheme.shapes.pill).padding(start = 10.dp, end = 12.dp, top = 6.dp, bottom = 6.dp),
                        style = MaterialTheme.typography.labelLarge.nums(fontSize = 12.5.sp),
                        color = colors.second,
                    )
                }
            }
        }
    }
}
