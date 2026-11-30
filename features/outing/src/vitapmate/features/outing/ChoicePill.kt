package vitapmate.features.outing

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.dp
import vitapmate.ui.Space
import vitapmate.ui.nums
import androidx.compose.foundation.shape.CircleShape

/** A selectable pill (a day, a slot, a place), fully round once picked; [caption] above the label (e.g. SUN); the label wraps to [lines]. */
@Composable
internal fun ChoicePill(label: String, selected: Boolean, onPress: () -> Unit, modifier: Modifier = Modifier, caption: String? = null, lines: Int = 1) {
    val scheme = MaterialTheme.colorScheme
    val spec = MaterialTheme.motionScheme.defaultEffectsSpec<androidx.compose.ui.graphics.Color>()
    val fill by animateColorAsState(if (selected) scheme.primary else scheme.surfaceContainerHigh, spec, label = "pill")
    val fg by animateColorAsState(if (selected) scheme.onPrimary else scheme.onSurface, spec, label = "pill-text")
    Surface(
        selected = selected,
        onClick = onPress,
        modifier = modifier.heightIn(min = 44.dp),
        shape = if (selected) CircleShape else MaterialTheme.shapes.large,
        color = fill,
        contentColor = fg,
    ) {
        Column(Modifier.padding(horizontal = Space.md, vertical = Space.sm), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
            caption?.let { Text(it, style = MaterialTheme.typography.labelSmall, color = fg.copy(alpha = 0.75f)) }
            Text(label, style = MaterialTheme.typography.labelLarge.nums(), textAlign = TextAlign.Center, maxLines = lines, overflow = TextOverflow.Ellipsis)
        }
    }
}
