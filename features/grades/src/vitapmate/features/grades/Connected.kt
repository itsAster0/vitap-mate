package vitapmate.features.grades

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppTheme
import vitapmate.ui.Radii
import vitapmate.ui.Space
import vitapmate.ui.connected

internal fun segment(i: Int, count: Int): Shape = connected(i, count, 28.dp, 6.dp, vertical = true)

internal fun attached(i: Int, count: Int): Shape = connected(i, count, Radii.xl, 6.dp, vertical = true)

@Composable
internal fun AccentBlock(modifier: Modifier = Modifier, shape: Shape = MaterialTheme.shapes.extraLarge, content: @Composable ColumnScope.() -> Unit) {
    val colors = CardDefaults.cardColors(containerColor = AppTheme.tones.accentTone.subtle, contentColor = MaterialTheme.colorScheme.onSurface)
    Card(modifier, shape, colors) { Column(Modifier.padding(Space.lg), content = content) }
}

@Composable
internal fun StepButton(icon: ImageVector, onPress: (() -> Unit)?, label: String, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    FilledTonalIconButton(
        onPress ?: {},
        modifier.size(34.dp),
        enabled = onPress != null,
        shape = CircleShape,
        colors = IconButtonDefaults.filledTonalIconButtonColors(containerColor = scheme.surfaceContainerHigh, contentColor = scheme.onSurface),
    ) { Icon(icon, label, Modifier.size(16.dp)) }
}
