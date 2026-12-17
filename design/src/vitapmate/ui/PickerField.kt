package vitapmate.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * A field that opens a picker, as a day's or a time's. [FieldLabel] goes above it and [FieldError]
 * below, with [error] for its red outline.
 */
@Composable
fun PickerField(
    icon: ImageVector,
    text: String,
    error: Boolean,
    onPress: () -> Unit,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.large,
) {
    val scheme = MaterialTheme.colorScheme
    Surface(
        onClick = onPress,
        modifier = modifier.height(48.dp),
        shape = shape,
        color = scheme.surfaceContainerHigh,
        border = if (error) BorderStroke(2.dp, scheme.error) else null,
    ) {
        Row(Modifier.padding(horizontal = Space.md), verticalAlignment = Alignment.CenterVertically) {
            Icon(icon, null, Modifier.size(16.dp), tint = scheme.onSurfaceVariant)
            Spacer(Modifier.width(Space.sm))
            Text(text, style = MaterialTheme.typography.bodyMedium.nums(), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
