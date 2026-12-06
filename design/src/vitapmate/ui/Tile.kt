package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.SurfaceRole

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Tile(
    title: String,
    tag: String,
    icon: ImageVector,
    shape: Shape,
    text: String,
    primary: Boolean,
    modifier: Modifier,
    onClick: (() -> Unit)? = null,
    action: @Composable ColumnScope.() -> Unit = {},
) {
    val scheme = MaterialTheme.colorScheme
    val design = AppTheme.design
    val contentColor = if (primary) scheme.onPrimary else scheme.onSurface
    val tileRole = if (primary) SurfaceRole.TilePrimary else SurfaceRole.Tile
    val resolvedShape = design.surface.containerShape(tileRole, design.shapes.tile)
    design.surface.Container(
        role = tileRole,
        modifier = modifier.fillMaxHeight().heightIn(min = 150.dp).testTag(tag),
        shape = resolvedShape,
        fill = if (primary) scheme.primary else AppTheme.colors.card,
        borderColor = null,
        onClick = onClick,
        padding = PaddingValues(start = 16.dp, top = 16.dp, end = 16.dp, bottom = 18.dp),
    ) {
        Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (design.surface.id == vitapmate.ui.system.EXPRESSIVE_ID) {
                Box(Modifier.size(50.dp).background(if (primary) scheme.onPrimary else scheme.secondaryContainer, shape), Alignment.Center) {
                    Icon(icon, null, Modifier.size(24.dp), tint = if (primary) scheme.primary else scheme.onSecondaryContainer)
                }
            } else {
                val resolvedIcon = design.controls.iconOverride(tag.removePrefix("more.")) ?: icon
                ThemeBadge(
                    role = vitapmate.ui.system.BadgeRole.Icon,
                    fill = if (primary) scheme.onPrimary else scheme.secondaryContainer,
                    modifier = Modifier.size(50.dp),
                ) {
                    design.controls.ThemedIcon(
                        icon = resolvedIcon,
                        contentDescription = null,
                        modifier = Modifier.size(24.dp),
                        tint = if (primary) scheme.primary else scheme.onSecondaryContainer,
                    )
                }
            }
            Spacer(Modifier.weight(1f).heightIn(min = 14.dp))
            Text(title, style = MaterialTheme.typography.titleMediumEmphasized, color = contentColor)
            Text(text, style = MaterialTheme.typography.bodySmall, color = if (primary) contentColor.copy(alpha = 0.72f) else scheme.onSurfaceVariant)
            action()
        }
    }
}
