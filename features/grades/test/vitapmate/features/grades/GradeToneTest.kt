package vitapmate.features.grades

import kotlin.test.Test
import kotlin.test.assertEquals

class GradeToneTest {
    @Test
    fun fixed2FormatsTwoDecimalPlaces() {
        assertEquals("0.00", 0.0.fixed2())
        assertEquals("0.00", (-0.001).fixed2())
        assertEquals("8.00", 8.0.fixed2())
        assertEquals("8.10", 8.1.fixed2())
        assertEquals("8.35", 8.35.fixed2())
        assertEquals("10.00", 9.995.fixed2())
        assertEquals("-0.05", (-0.05).fixed2())
    }

    @Test
    fun creditsLabelOmitsWholeDecimals() {
        assertEquals("0", 0.0.creditsLabel())
        assertEquals("4", 4.0.creditsLabel())
        assertEquals("1.5", 1.5.creditsLabel())
        assertEquals("3.3", 3.25.creditsLabel())
    }
}
