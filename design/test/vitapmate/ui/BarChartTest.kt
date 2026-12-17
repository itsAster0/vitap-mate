package vitapmate.ui

import kotlin.test.Test
import kotlin.test.assertEquals

class BarChartTest {
    private fun heights(vararg values: Double, min: Double? = null, max: Double? = null) =
        barHeights(values.map { ChartEntry("", it) }, min, max)

    @Test
    fun barsStandOnZeroUnlessToldOtherwise() {
        assertEquals(listOf(0.5f, 1f), heights(5.0, 10.0))
        assertEquals(listOf(0.25f, 0.5f), heights(5.0, 10.0, max = 20.0))
        assertEquals(listOf(0f, 1f), heights(5.0, 10.0, min = 5.0))
        assertEquals(listOf(0f, 0.5f, 1f), heights(-10.0, 0.0, 10.0))
    }

    @Test
    fun barsStayOnTheAxis() {
        assertEquals(listOf(0f, 1f), heights(-5.0, 50.0, min = 0.0, max = 10.0))
        assertEquals(listOf(0f, 0f), heights(0.0, 0.0))
        assertEquals(listOf(0f), heights(3.0, min = 8.0, max = 8.0))
    }
}
