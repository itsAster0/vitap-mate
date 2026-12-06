package vitapmate.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import vitapmate.ui.system.SurfaceRole

@Composable
fun Surface(
    modifier: Modifier = Modifier,
    onPress: (() -> Unit)? = null,
    padding: PaddingValues = PaddingValues(Space.lg),
    color: Color? = null,
    borderColor: Color? = null,
    semanticsLabel: String? = null,
    role: SurfaceRole = SurfaceRole.Card,
    content: @Composable () -> Unit,
) {
    val fill = color ?: AppTheme.colors.card
    val design = AppTheme.design
    val box = @Composable { m: Modifier ->
        val resolvedShape = design.surface.containerShape(role, design.shapes.large)
        design.surface.Container(
            role = role,
            modifier = m,
            shape = resolvedShape,
            fill = fill,
            borderColor = borderColor,
            onClick = null,
            padding = padding,
        ) { content() }
    }
    if (onPress == null) box(modifier) else PressScale(onPress, modifier, semanticsLabel) { box(Modifier) }
}
