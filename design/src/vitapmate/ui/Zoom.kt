package vitapmate.ui

import androidx.compose.animation.core.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.IntSize
import com.composables.icons.lucide.LocateFixed
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import vitapmate.ui.system.IconActionKind

/** Pinch, double-tap and pan of one view: [zoomGestures] drives it, [zoomed] draws it, [ZoomRecenter] undoes it. */
@Stable
class ZoomState internal constructor(initial: Float, private val scope: CoroutineScope) {
    var scale by mutableFloatStateOf(initial.coerceIn(MIN, MAX))
        private set
    var offset by mutableStateOf(Offset.Zero)
        private set
    private var size = IntSize.Zero
    private var running: Job? = null

    /** The current touch moved past the slop, so its release isn't a tap. */
    internal var dragged = false

    /**
     * Moves the zoomed view by what its list can't scroll. Without it, the bottom of the last page
     * (or of a lone page that fits the screen) is out of one finger's reach.
     */
    internal val pastList = object : NestedScrollConnection {
        override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
            // A fling still running must not stop the zoom animation.
            if (running?.isActive == true) return Offset.Zero
            // The list sits inside the scaled layer, so its distances are in unscaled pixels.
            val next = clamp(offset + Offset(0f, available.y * scale), scale)
            val moved = (next.y - offset.y) / scale
            offset = next
            return Offset(0f, moved)
        }
    }

    fun reset() = animateTo(1f, Offset.Zero)

    internal fun resize(to: IntSize) {
        size = to
        offset = clamp(offset, scale)
    }

    internal fun transform(factor: Float, centroid: Offset, pan: Offset) {
        running?.cancel()
        val next = (scale * factor).coerceIn(MIN, MAX)
        offset = clamp(centroid - (centroid - offset) * (next / scale) + pan, next)
        scale = next
    }

    internal fun toggle(at: Offset) = if (scale > 1.05f) reset() else animateTo(2.5f, clamp(at - at * 2.5f, 2.5f))

    private fun animateTo(s: Float, o: Offset) {
        running?.cancel()
        val fromScale = scale
        val fromOffset = offset
        running = scope.launch {
            animate(0f, 1f, animationSpec = spring(Spring.DampingRatioLowBouncy, Spring.StiffnessMediumLow)) { t, _ ->
                scale = fromScale + (s - fromScale) * t
                offset = fromOffset + (o - fromOffset) * t
            }
        }
    }

    // The reset's spring dips below MIN for a moment, where there is nothing to pan.
    private fun clamp(o: Offset, s: Float): Offset {
        val spare = 1 - s.coerceAtLeast(MIN)
        return Offset(o.x.coerceIn(size.width * spare, 0f), o.y.coerceIn(size.height * spare, 0f))
    }

    companion object {
        const val MIN = 1f
        const val MAX = 5f
    }
}

@Composable
fun rememberZoom(initial: Float = 1f): ZoomState {
    val scope = rememberCoroutineScope()
    return remember { ZoomState(initial, scope) }
}

/** Goes outside [zoomed]. With [list], the vertical drags scroll the list inside first. */
fun Modifier.zoomGestures(zoom: ZoomState, list: Boolean): Modifier = this
    .onSizeChanged(zoom::resize)
    .then(if (list) Modifier.nestedScroll(zoom.pastList) else Modifier)
    .pointerInput(zoom) { detectTapGestures(onDoubleTap = { if (!zoom.dragged) zoom.toggle(it) }) }
    .pointerInput(zoom, list) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false)
            zoom.dragged = false
            var moved = Offset.Zero
            do {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                val fingers = event.changes.count { it.pressed }
                if (fingers > 1) {
                    zoom.transform(event.calculateZoom(), event.calculateCentroid(), event.calculatePan())
                    event.changes.forEach { it.consume() }
                } else if (fingers == 1 && zoom.scale > 1.01f) {
                    val pan = event.calculatePan()
                    moved += pan
                    if (moved.getDistance() > viewConfiguration.touchSlop) zoom.dragged = true
                    zoom.transform(1f, Offset.Zero, if (list) Offset(pan.x, 0f) else pan)
                    if (!list) event.changes.forEach { it.consume() }
                }
            } while (event.changes.any { it.pressed })
        }
    }

fun Modifier.zoomed(zoom: ZoomState): Modifier = graphicsLayer {
    transformOrigin = TransformOrigin(0f, 0f)
    scaleX = zoom.scale
    scaleY = zoom.scale
    translationX = zoom.offset.x
    translationY = zoom.offset.y
}

@Composable
fun BoxScope.ZoomRecenter(zoom: ZoomState, tag: String, modifier: Modifier = Modifier) {
    if (zoom.scale > 1.01f) {
        IconAction(zoom::reset, "Re-centre", modifier.align(Alignment.BottomEnd).padding(Space.md).testTag(tag), kind = IconActionKind.Tonal) {
            Icon(Lucide.LocateFixed, "Re-centre")
        }
    }
}
