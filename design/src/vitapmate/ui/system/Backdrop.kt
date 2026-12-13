package vitapmate.ui.system

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.unit.IntSize

/**
 * Shared backdrop layer recorded by [BackdropHost]. Any [ThemePack] renderer that needs live
 * pixels behind floating chrome sets `needsBackdrop = true` and reads [LocalBackdrop].
 */
@Stable
class BackdropState(val layer: GraphicsLayer) {
    var rootPosition by mutableStateOf(Offset.Zero)
        internal set
    var size by mutableStateOf(IntSize.Zero)
        internal set
    var recorded: Boolean = false
        internal set
}

val LocalBackdrop = compositionLocalOf<BackdropState?> { null }

/**
 * Records [content] into a [GraphicsLayer] when [enabled] is true and exposes it via
 * [LocalBackdrop] to sibling [overlay] chrome (nav bar, toasts, floating controls).
 * Keeps [content] and [overlay] in the exact same composition slots regardless of [enabled] so
 * toggling a backdrop-using theme never unmounts or remounts the navigation tree.
 */
@Composable
fun BackdropHost(
    enabled: Boolean,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
    overlay: @Composable BoxScope.() -> Unit,
) {
    val state: BackdropState? = if (enabled) {
        val layer = rememberGraphicsLayer()
        remember(layer) { BackdropState(layer) }
    } else {
        null
    }
    Box(modifier) {
        val contentModifier = if (state != null) {
            Modifier
                .fillMaxSize()
                .onGloballyPositioned { coords ->
                    if (!coords.isAttached) return@onGloballyPositioned
                    val pos = coords.positionInRoot()
                    if (state.rootPosition != pos) state.rootPosition = pos
                    if (state.size != coords.size) state.size = coords.size
                }
                .drawWithContent {
                    if (size.width > 0f && size.height > 0f && !state.layer.isReleased) {
                        state.layer.record { this@drawWithContent.drawContent() }
                        state.recorded = true
                        drawLayer(state.layer)
                    } else {
                        drawContent()
                    }
                }
        } else {
            Modifier.fillMaxSize()
        }
        Box(contentModifier, content = content)
        CompositionLocalProvider(LocalBackdrop provides state) {
            overlay()
        }
    }
}
