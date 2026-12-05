package vitapmate.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role

/**
 * Ripple-free tap with spring press-bounce (0.97, plus optional [pressedScale]).
 */
@Composable
fun Modifier.tappable(
    onPress: (() -> Unit)?,
    label: String? = null,
    role: Role? = null,
    haptic: Boolean = false,
    pressedScale: Float = 1f,
    interaction: MutableInteractionSource = remember { MutableInteractionSource() },
): Modifier {
    val view = LocalView.current
    val pressed by interaction.collectIsPressedAsState()
    val spring = MaterialTheme.motionScheme.fastSpatialSpec<Float>()
    val bounce by animateFloatAsState(if (pressed) 0.97f else 1f, spring)
    val extra by animateFloatAsState(if (pressed) pressedScale else 1f, spring)
    return graphicsLayer { scaleX = bounce * extra; scaleY = bounce * extra }
        .clickable(interaction, null, onPress != null, label, role) {
            if (haptic) Haptics(view).tick()
            onPress?.invoke()
        }
}
