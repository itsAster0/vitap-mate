package vitapmate.ui

import androidx.compose.foundation.layout.*
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.SurfaceRole

/** A quiet tinted note: an icon, an optional [title], [text], and [extra] (links, buttons) below. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Callout(
    icon: ImageVector,
    tone: Tone,
    text: String,
    modifier: Modifier = Modifier,
    title: String? = null,
    extra: @Composable () -> Unit = {},
) {
    val design = AppTheme.design
    design.surface.Container(
        role = SurfaceRole.Tile,
        modifier = modifier.fillMaxWidth(),
        shape = design.shapes.large,
        fill = tone.subtle,
        borderColor = null,
        onClick = null,
        padding = PaddingValues(Space.md),
    ) {
        Column {
            Row(horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                Icon(icon, null, Modifier.padding(top = 1.dp).size(18.dp), tint = tone.base)
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    title?.let { Text(it, style = MaterialTheme.typography.titleSmallEmphasized, color = tone.onSubtle) }
                    Text(text, style = MaterialTheme.typography.bodySmall, color = tone.onSubtle)
                }
            }
            Spacer(Modifier.height(Space.xs))
            extra()
        }
    }
}
