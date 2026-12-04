package vitapmate.features.coursepage

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.BookOpen
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.FlaskConical
import com.composables.icons.lucide.Lucide
import vitapmate.domain.CourseGroup
import vitapmate.domain.CoursePart
import vitapmate.ui.AppTheme
import vitapmate.ui.SectionCard
import vitapmate.ui.Space
import vitapmate.ui.tappable

/** Words a course's monogram skips. */
private val MINOR_WORDS = setOf("and", "of", "the", "to", "in", "for")

/**
 * The course's monogram on a shape and tint picked from its code (the same pairing every time),
 * the code over its title, and one joined row of tonal buttons, one per part (lab in the lab
 * tone): small inner corners, fully rounded outer ends.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun CourseCard(group: CourseGroup, onOpen: (CoursePart) -> Unit, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val pick = group.code.hashCode()
    val mark = listOf(MaterialShapes.Cookie7Sided, MaterialShapes.Clover4Leaf, MaterialShapes.Sunny, MaterialShapes.Cookie6Sided)[pick.mod(4)]
    val markTone = listOf(tones.accentTone, tones.lab, tones.success, tones.warning)[(pick / 4).mod(4)]
    val monogram = remember(group.title) {
        group.title.split(Regex("[^\\p{L}\\p{N}]+")).filter { it.isNotEmpty() && it.lowercase() !in MINOR_WORDS }.take(2).joinToString("") { it.take(1).uppercase() }
    }
    SectionCard(modifier.fillMaxWidth(), shape = MaterialTheme.shapes.extraLarge) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            // Decorative: the title next to it is what a screen reader reads.
            Box(Modifier.size(46.dp).background(markTone.subtle, mark.toShape()).clearAndSetSemantics {}, Alignment.Center) {
                Text(monogram, style = MaterialTheme.typography.labelLargeEmphasized, color = markTone.onSubtle, maxLines = 1)
            }
            Spacer(Modifier.width(Space.md))
            Column(Modifier.weight(1f)) {
                Text(group.code, style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
                Text(group.title, style = MaterialTheme.typography.titleMediumEmphasized, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        Spacer(Modifier.height(Space.md))
        Row(Modifier.fillMaxWidth().clip(CircleShape), horizontalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
            group.parts.forEach { part ->
                val tone = if (part.lab) AppTheme.tones.lab else AppTheme.tones.accentTone
                Row(
                    Modifier.weight(1f)
                        .height(44.dp)
                        .background(tone.subtle, ListItemDefaults.segmentedShapes(1, 3).shape)
                        .tappable({ onOpen(part) }, part.label, Role.Button, haptic = true, pressedScale = 0.97f)
                        .testTag("coursepage.part.${part.id}")
                        .padding(horizontal = Space.sm),
                    horizontalArrangement = Arrangement.Center,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(if (part.lab) Lucide.FlaskConical else Lucide.BookOpen, null, Modifier.size(16.dp), tint = tone.onSubtle)
                    Spacer(Modifier.width(Space.sm))
                    Text(part.label, style = MaterialTheme.typography.labelLarge, color = tone.onSubtle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Spacer(Modifier.width(Space.xs))
                    Icon(Lucide.ChevronRight, null, Modifier.size(15.dp), tint = tone.onSubtle)
                }
            }
        }
    }
}
