package vitapmate.features.grades

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppTheme
import vitapmate.ui.IconAction
import vitapmate.ui.Radii
import vitapmate.ui.Space
import vitapmate.ui.connected
import vitapmate.ui.system.IconActionKind

@Composable
internal fun segment(i: Int, count: Int): Shape =
    connected(i, count, AppTheme.shapes.cornerRadius(28.dp), AppTheme.shapes.cornerRadius(6.dp), vertical = true)

@Composable
internal fun attached(i: Int, count: Int): Shape =
    connected(i, count, AppTheme.shapes.cornerRadius(Radii.xl), AppTheme.shapes.cornerRadius(6.dp), vertical = true)

@Composable
internal fun AccentBlock(modifier: Modifier = Modifier, shape: Shape = AppTheme.shapes.extraLarge, content: @Composable ColumnScope.() -> Unit) {
    val colors = CardDefaults.cardColors(containerColor = AppTheme.tones.accentTone.subtle, contentColor = MaterialTheme.colorScheme.onSurface)
    Card(modifier, shape, colors) { Column(Modifier.padding(Space.lg), content = content) }
}

@Composable
internal fun StepButton(icon: ImageVector, onPress: (() -> Unit)?, label: String, modifier: Modifier = Modifier) {
    IconAction(onPress, label, modifier.size(34.dp), kind = IconActionKind.Tonal) {
        Icon(icon, label, Modifier.size(16.dp))
    }
}
