package vitapmate.ui.system

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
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
    var frame by mutableLongStateOf(0L)
        internal set
    var ready by mutableStateOf(false)
        internal set
}

val LocalBackdrop = staticCompositionLocalOf<BackdropState?> { null }

/**
 * Records [content] into a [GraphicsLayer] when [enabled] is true and exposes it via
 * [LocalBackdrop] to sibling [overlay] chrome (nav bar, toasts, floating controls).
 * When [enabled] is false, renders plain [Box] with zero offscreen allocation or extra pass.
 */
@Composable
fun BackdropHost(
    enabled: Boolean,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
    overlay: @Composable BoxScope.() -> Unit,
) {
    if (!enabled) {
        CompositionLocalProvider(LocalBackdrop provides null) {
            Box(modifier) {
                content()
                overlay()
            }
        }
        return
    }
    val layer = rememberGraphicsLayer()
    val state = remember(layer) { BackdropState(layer) }
    Box(modifier) {
        Box(
            Modifier
                .fillMaxSize()
                .onGloballyPositioned { coords ->
                    state.rootPosition = coords.positionInRoot()
                    state.size = coords.size
                }
                .drawWithContent {
                    if (size.width > 0f && size.height > 0f) {
                        layer.record { this@drawWithContent.drawContent() }
                        state.ready = true
                        state.frame = state.frame + 1L
                        drawLayer(layer)
                    } else {
                        drawContent()
                    }
                },
            content = content,
        )
        CompositionLocalProvider(LocalBackdrop provides state) {
            overlay()
        }
    }
}
