package vitapmate.ui

import androidx.compose.runtime.MonotonicFrameClock
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.unit.IntSize
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation

class ZoomTest {
    /** Every frame comes at once, so an animation is over when the call that started it returns. */
    private class InstantFrames : MonotonicFrameClock {
        private var now = 0L
        override suspend fun <R> withFrameNanos(onFrame: (Long) -> R): R {
            now += 16_000_000
            return onFrame(now)
        }
    }

    /** No frame ever comes, so an animation stays running. */
    private object NoFrames : MonotonicFrameClock {
        override suspend fun <R> withFrameNanos(onFrame: (Long) -> R): R = awaitCancellation()
    }

    private fun zoom(initial: Float = 1f, frames: MonotonicFrameClock = InstantFrames()) =
        ZoomState(initial, CoroutineScope(Dispatchers.Unconfined + frames)).apply { resize(IntSize(100, 200)) }

    private fun ZoomState.pan(x: Float, y: Float) = transform(1f, Offset.Zero, Offset(x, y))

    private fun ZoomState.scrollPastList(y: Float) = pastList.onPostScroll(Offset.Zero, Offset(0f, y), NestedScrollSource.UserInput).y

    private fun ZoomState.assertAt(scale: Float, x: Float, y: Float) {
        assertEquals(scale, this.scale, 0.001f)
        assertEquals(x, offset.x, 0.01f)
        assertEquals(y, offset.y, 0.01f)
    }

    @Test
    fun scaleStaysWithinBounds() {
        for ((initial, expected) in listOf(0.2f to ZoomState.MIN, 3f to 3f, 40f to ZoomState.MAX)) assertEquals(expected, zoom(initial).scale)
        val zoom = zoom()
        zoom.transform(100f, Offset.Zero, Offset.Zero)
        assertEquals(ZoomState.MAX, zoom.scale)
        zoom.transform(0.001f, Offset(50f, 50f), Offset.Zero)
        zoom.assertAt(ZoomState.MIN, 0f, 0f)
    }

    @Test
    fun pinchKeepsThePointUnderTheFingers() {
        val zoom = zoom()
        zoom.transform(2f, Offset(50f, 100f), Offset.Zero)
        zoom.assertAt(2f, -50f, -100f)
        zoom.transform(1.5f, Offset(20f, 40f), Offset(5f, -5f))
        zoom.assertAt(3f, -80f, -175f)
    }

    @Test
    fun panStopsAtTheEdges() {
        val zoom = zoom(2f)
        zoom.pan(-30f, -40f)
        zoom.assertAt(2f, -30f, -40f)
        zoom.pan(-999f, -999f)
        zoom.assertAt(2f, -100f, -200f)
        zoom.pan(999f, 999f)
        zoom.assertAt(2f, 0f, 0f)
        val unzoomed = zoom()
        unzoomed.pan(-30f, 40f)
        unzoomed.assertAt(1f, 0f, 0f)
    }

    @Test
    fun shrinkingTheViewPullsThePanBackInside() {
        val zoom = zoom(2f)
        zoom.pan(-100f, -200f)
        zoom.resize(IntSize(60, 80))
        zoom.assertAt(2f, -60f, -80f)
    }

    @Test
    fun theViewMovesByWhatTheListCannotScroll() {
        val zoom = zoom(2f)
        assertEquals(-30f, zoom.scrollPastList(-30f), 0.01f)
        zoom.assertAt(2f, 0f, -60f)
        assertEquals(-70f, zoom.scrollPastList(-500f), 0.01f)
        zoom.assertAt(2f, 0f, -200f)
        assertEquals(100f, zoom.scrollPastList(500f), 0.01f)
        zoom.assertAt(2f, 0f, 0f)
        assertEquals(0f, zoom().scrollPastList(-30f), 0.01f)
    }

    @Test
    fun aFlingDoesNotMoveTheViewDuringAnAnimation() {
        val zoom = zoom(2f, NoFrames)
        zoom.pan(-50f, -50f)
        zoom.reset()
        assertEquals(0f, zoom.scrollPastList(-30f))
        zoom.assertAt(2f, -50f, -50f)
        zoom.pan(-10f, 0f)
        assertEquals(-30f, zoom.scrollPastList(-30f), 0.01f)
    }

    @Test
    fun resetGoesBackToTheWholeView() {
        val zoom = zoom(4f)
        zoom.pan(-120f, -300f)
        zoom.reset()
        zoom.assertAt(1f, 0f, 0f)
    }

    @Test
    fun toggleZoomsInAtThePointThenOut() {
        for (at in listOf(Offset.Zero, Offset(40f, 80f), Offset(100f, 200f))) {
            val zoom = zoom()
            zoom.toggle(at)
            zoom.assertAt(2.5f, at.x * -1.5f, at.y * -1.5f)
            assertTrue(zoom.scale in ZoomState.MIN..ZoomState.MAX)
            zoom.toggle(at)
            zoom.assertAt(1f, 0f, 0f)
        }
    }
}
