package vitapmate.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.SurfaceRole

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SectionCard(
    modifier: Modifier = Modifier,
    title: String? = null,
    subtitle: String? = null,
    action: (@Composable () -> Unit)? = null,
    onClick: (() -> Unit)? = null,
    shape: Shape = AppTheme.shapes.large,
    content: @Composable ColumnScope.() -> Unit,
) {
    val design = AppTheme.design
    val pad = design.dp(Space.lg)
    val resolvedShape = design.surface.containerShape(SurfaceRole.Card, shape)
    design.surface.Container(
        role = SurfaceRole.Card,
        modifier = modifier,
        shape = resolvedShape,
        fill = AppTheme.colors.card,
        borderColor = null,
        onClick = onClick,
        padding = PaddingValues(pad),
    ) {
        Column {
            if (title != null || action != null) {
                Row(
                    Modifier.padding(bottom = if (subtitle == null) Space.md else 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(title.orEmpty(), Modifier.weight(1f), style = MaterialTheme.typography.titleMediumEmphasized)
                    action?.invoke()
                }
            }
            subtitle?.let {
                Text(
                    it,
                    Modifier.padding(bottom = Space.md),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            content()
        }
    }
}
