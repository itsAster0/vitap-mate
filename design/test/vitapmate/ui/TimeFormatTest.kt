package vitapmate.ui

import kotlin.test.Test
import kotlin.test.assertEquals

class TimeFormatTest {
    @Test
    fun nextTickMsAdvancesToNextExactBoundary() {
        assertEquals(60_000L, nextTickMs(0L, 60_000L))
        assertEquals(60_000L, nextTickMs(59_999L, 60_000L))
        assertEquals(120_000L, nextTickMs(60_000L, 60_000L))
        assertEquals(2_000L, nextTickMs(1_000L, 1_000L))
        assertEquals(2_000L, nextTickMs(1_500L, 1_000L))
    }
}
