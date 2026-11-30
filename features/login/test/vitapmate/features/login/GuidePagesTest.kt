package vitapmate.features.login

import kotlin.test.Test
import androidx.compose.ui.geometry.Offset
import kotlin.test.assertEquals

class GuidePagesTest {
    @Test
    fun aZoomedScreenshotPansOnlyToItsEdges() {
        assertEquals(Offset.Zero, panWithin(Offset(50f, -50f), 1f, 100f, 200f))
        assertEquals(Offset.Zero, panWithin(Offset(50f, -50f), 0.5f, 100f, 200f))
        assertEquals(Offset.Zero, panWithin(Offset(50f, -50f), 2f, 0f, 200f))
        // At 2x, 100 × 200 overflows by 50 and 100 each side.
        assertEquals(Offset(50f, -100f), panWithin(Offset(80f, -300f), 2f, 100f, 200f))
        assertEquals(Offset(10f, 20f), panWithin(Offset(10f, 20f), 2f, 100f, 200f))
    }
}
