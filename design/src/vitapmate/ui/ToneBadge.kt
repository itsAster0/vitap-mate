package vitapmate.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import vitapmate.ui.system.SurfaceRole

val neutralTone: Tone
    @Composable get() = AppTheme.colors.run { Tone(mutedForeground, secondary, mutedForeground) }

/** Grey for what has no state yet, as a class not posted: an outline dot on a raised fill. */
val quietTone: Tone
    @Composable get() = MaterialTheme.colorScheme.run { Tone(outline, surfaceContainerHigh, onSurfaceVariant) }

/** A small pill of text. [highlights] marks the parts of [label] that a search matched. */
@Composable
fun ToneBadge(
    label: String,
    modifier: Modifier = Modifier,
    tone: Tone = neutralTone,
    icon: ImageVector? = null,
    solid: Boolean = false,
    highlights: List<IntRange> = emptyList(),
) {
    val fg = if (solid) AppTheme.colors.background else tone.onSubtle
    val design = AppTheme.design
    design.surface.Container(
        role = SurfaceRole.Chip,
        modifier = modifier,
        shape = design.shapes.pill,
        fill = if (solid) tone.base else tone.subtle,
        borderColor = null,
        onClick = null,
        padding = PaddingValues(horizontal = 8.dp, vertical = 3.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            icon?.let {
                Icon(it, null, Modifier.size(11.dp), tint = fg)
                Spacer(Modifier.width(4.dp))
            }
            val style = numStyle(10.5.sp, FontWeight.W700, fg, 1.3.em, 0.4.sp)
            if (highlights.isEmpty()) {
                Text(label, style = style)
            } else {
                HighlightedText(label, highlights, style, fg, highlightWeight = FontWeight.W700)
            }
        }
    }
}
