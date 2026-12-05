package vitapmate.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Lucide

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun GroupItem(
    title: String,
    tag: String,
    icon: ImageVector? = null,
    supporting: String? = null,
    enabled: Boolean = true,
    onClick: (() -> Unit)? = null,
    trailing: @Composable (() -> Unit)? = null,
    tone: Tone? = null,
    on: Boolean = false,
    below: (@Composable () -> Unit)? = null,
    highlight: Boolean = false,
    iconShape: Shape? = null,
    lead: (@Composable () -> Unit)? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val motion = MaterialTheme.motionScheme
    val inGroup = LocalInGroup.current
    val tones = AppTheme.tones
    val container = if (highlight) tones.accentTone.subtle else if (inGroup) AppTheme.colors.card else Color.Transparent
    val headline = @Composable {
        Text(title, style = MaterialTheme.typography.bodyLarge, color = tone?.onSubtle ?: scheme.onSurface, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
    val support: (@Composable () -> Unit)? = if (supporting == null && below == null) null else {
        {
            Column {
                if (supporting != null) Text(supporting, style = MaterialTheme.typography.bodyMedium, color = if (highlight) tones.accentTone.onSubtle else scheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
                below?.invoke()
            }
        }
    }
    val leading: (@Composable () -> Unit)? = lead ?: icon?.let {
        {
            val lit = on && tone == null
            val corner by animateDpAsState(if (lit) 14.dp else 20.dp, motion.defaultSpatialSpec())
            val fill by animateColorAsState(if (lit) scheme.primary else if (highlight) tones.accent else tone?.subtle ?: scheme.secondaryContainer, motion.defaultEffectsSpec())
            val tint by animateColorAsState(if (lit) scheme.onPrimary else if (highlight) tones.onAccent else tone?.base ?: scheme.onSecondaryContainer, motion.defaultEffectsSpec())
            Box(Modifier.size(40.dp).background(fill, if (iconShape != null && !lit) iconShape else RoundedCornerShape(corner)), Alignment.Center) {
                Icon(it, null, Modifier.size(20.dp), tint = tint)
            }
        }
    }
    val shapes = ListItemDefaults.segmentedShapes(1, 3)
    if (onClick != null) {
        SegmentedListItem(
            onClick = onClick,
            shapes = shapes,
            modifier = Modifier.testTag(tag),
            enabled = enabled,
            leadingContent = leading,
            trailingContent = trailing,
            supportingContent = support,
            colors = ListItemDefaults.segmentedColors(containerColor = container),
            contentPadding = if (inGroup) ListItemDefaults.ContentPadding else PaddingValues(vertical = 8.dp),
            content = headline,
        )
    } else {
        Row(
            Modifier.fillMaxWidth().heightIn(min = if (supporting == null) 56.dp else 72.dp).clip(shapes.shape).background(container).testTag(tag)
                .padding(if (inGroup) ListItemDefaults.ContentPadding else PaddingValues(vertical = 8.dp)),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(Modifier.weight(1f).alpha(if (enabled) 1f else 0.5f), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                leading?.invoke()
                Column(Modifier.weight(1f)) {
                    headline()
                    support?.invoke()
                }
            }
            trailing?.invoke()
        }
    }
}

@Composable
fun ItemSwitch(checked: Boolean, onCheckedChange: ((Boolean) -> Unit)?, enabled: Boolean = true) = Switch(
    checked,
    onCheckedChange,
    enabled = enabled,
    thumbContent = if (checked) ({ Icon(Lucide.Check, null, Modifier.size(SwitchDefaults.IconSize)) }) else null,
)

@Composable
fun Chevron() = Icon(Lucide.ChevronRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
fun TrailingValue(text: String) = Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
