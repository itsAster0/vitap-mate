package vitapmate.features.profile

import androidx.compose.animation.*
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.Lucide
import vitapmate.core.FieldGroup
import vitapmate.ui.AppTheme
import vitapmate.ui.FieldRow
import vitapmate.ui.Segment
import vitapmate.ui.SegmentShape
import vitapmate.ui.Space
import vitapmate.ui.nums
import vitapmate.ui.tappable

@Composable
internal fun Fields(groups: List<FieldGroup>) {
    groups.forEachIndexed { i, group ->
        if (group.title.isNotBlank()) {
            Text(
                group.title,
                Modifier.padding(top = if (i == 0) 0.dp else Space.md, bottom = 2.dp),
                style = MaterialTheme.typography.labelMedium,
                color = AppTheme.tones.accent,
            )
        }
        group.fields.forEach { FieldRow(it) }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun Expandable(label: String, tag: String, count: Int? = null, header: Boolean = true, accent: Color = AppTheme.tones.accent, content: @Composable () -> Unit) {
    var open by rememberSaveable(tag) { mutableStateOf(false) }
    val motion = MaterialTheme.motionScheme
    val chevron by animateFloatAsState(if (open) 180f else 0f, motion.defaultSpatialSpec())
    val scheme = MaterialTheme.colorScheme
    Column {
        Row(
            Modifier.fillMaxWidth().heightIn(min = if (header) 56.dp else 48.dp).clip(SegmentShape).background(AppTheme.colors.card)
                .tappable({ open = !open }, label).padding(horizontal = Space.lg, vertical = Space.sm).testTag(tag),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                label,
                Modifier.weight(1f),
                style = if (header) MaterialTheme.typography.titleMedium else MaterialTheme.typography.labelLarge,
                color = if (header) scheme.onSurface else accent,
            )
            if (count != null && !open) {
                Text(
                    "$count",
                    Modifier.background(scheme.surfaceContainerHigh, AppTheme.shapes.pill).widthIn(min = 26.dp).padding(horizontal = Space.sm, vertical = 2.dp),
                    style = MaterialTheme.typography.labelMediumEmphasized.nums(),
                    color = scheme.onSurface,
                    textAlign = TextAlign.Center,
                )
            }
            Spacer(Modifier.width(Space.sm))
            Icon(Lucide.ChevronDown, null, Modifier.size(18.dp).rotate(chevron), tint = if (header) scheme.onSurfaceVariant else accent)
        }
        AnimatedVisibility(
            open,
            enter = expandVertically(motion.defaultSpatialSpec()) + fadeIn(motion.defaultEffectsSpec()),
            exit = shrinkVertically(motion.fastSpatialSpec()) + fadeOut(motion.fastEffectsSpec()),
        ) { Segment(Modifier.padding(top = ListItemDefaults.SegmentedGap)) { content() } }
    }
}
