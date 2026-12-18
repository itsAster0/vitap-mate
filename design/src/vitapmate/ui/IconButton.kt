package vitapmate.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.IconActionKind

@Composable
fun IconButton(icon: ImageVector, onPress: (() -> Unit)?, label: String, modifier: Modifier = Modifier) =
    IconButton(onPress, label, modifier) { Icon(icon, label, Modifier.size(18.dp)) }

@Composable
fun IconButton(onPress: (() -> Unit)?, label: String, modifier: Modifier = Modifier, content: @Composable () -> Unit) =
    AppTheme.design.controls.IconAction(onPress, label, modifier, IconActionKind.Outline, content)

@Composable
fun IconAction(
    icon: ImageVector,
    onPress: (() -> Unit)?,
    label: String,
    modifier: Modifier = Modifier,
    kind: IconActionKind = IconActionKind.Plain,
) = AppTheme.design.controls.IconAction(onPress, label, modifier, kind) { Icon(icon, label, Modifier.size(18.dp)) }

@Composable
fun IconAction(
    onPress: (() -> Unit)?,
    label: String,
    modifier: Modifier = Modifier,
    kind: IconActionKind = IconActionKind.Plain,
    content: @Composable () -> Unit,
) = AppTheme.design.controls.IconAction(onPress, label, modifier, kind, content)

/** A top bar's 24 dp icon; a new one fades and turns in. */
@Composable
fun TurningIcon(icon: ImageVector) {
    AnimatedContent(icon, transitionSpec = { fadeIn(tween(200)) togetherWith fadeOut(tween(200)) }, label = "icon") { shown ->
        val turn by transition.animateFloat({ tween(200) }, label = "turn") { if (it == EnterExitState.Visible) 0f else -90f }
        Icon(shown, null, Modifier.size(24.dp).graphicsLayer { rotationZ = turn })
    }
}
