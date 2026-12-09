package vitapmate.features.marks

import kotlin.test.Test
import kotlin.test.assertEquals

class ScoreTest {
    @Test
    fun marksRoundsHalfUpAndStripsTrailingZeros() {
        assertEquals("0", 0.0.marks())
        assertEquals("0", (-0.0).marks())
        assertEquals("0", (-0.001).marks())
        assertEquals("0", 0.0049.marks())
        assertEquals("0.01", 0.005.marks())
        assertEquals("0", 1.5e-4.marks())
        assertEquals("10", 10.0.marks())
        assertEquals("10.5", 10.50.marks())
        assertEquals("10.25", 10.25.marks())
        assertEquals("12.35", 12.345.marks())
        assertEquals("10.26", 10.255.marks())
        assertEquals("100", 99.995.marks())
        assertEquals("-1.26", (-1.255).marks())
        assertEquals("12500000", 1.25e7.marks())
    }

    @Test
    fun percentLabelRoundsHalfUpToWholePercent() {
        assertEquals("0%", 0.0.percentLabel())
        assertEquals("0%", (-0.0).percentLabel())
        assertEquals("0%", (-0.001).percentLabel())
        assertEquals("0%", 0.49.percentLabel())
        assertEquals("1%", 0.5.percentLabel())
        assertEquals("-1%", (-0.5).percentLabel())
        assertEquals("74%", 74.49.percentLabel())
        assertEquals("75%", 74.5.percentLabel())
        assertEquals("100%", 99.5.percentLabel())
    }
}
