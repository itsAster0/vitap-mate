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

    @Test
    fun clockAndDurationFormattingMatchExpected() {
        assertEquals("00:05", clock(5, h24 = true))
        assertEquals("12:05 AM", clock(5, h24 = false))
        assertEquals("12:00 PM", clock(12 * 60, h24 = false))
        assertEquals("1:07 PM", clock(13 * 60 + 7, h24 = false))
        assertEquals("23:59", clock(23 * 60 + 59, h24 = true))
        assertEquals("11:59 PM", clock(23 * 60 + 59, h24 = false))

        assertEquals("0 ms", durationText(-5))
        assertEquals("46 ms", durationText(46))
        assertEquals("1.0 s", durationText(1_000))
        assertEquals("8.4 s", durationText(8_400))
        assertEquals("8.5 s", durationText(8_450))
        assertEquals("27 s", durationText(27_000))
        assertEquals("2m 5s", durationText(125_000))
    }

    @Test
    fun calendarMonthMathHandlesLeapAndRegularYears() {
        // 1970-01-01 = 0, 1970-01-15 = 14
        assertEquals(0, firstOfMonth(0))
        assertEquals(0, firstOfMonth(14))
        assertEquals(31, daysInMonth(0))

        // 2024-02-01 = 19754 (leap year), 2024-02-29 = 19782
        assertEquals(19754, firstOfMonth(19754))
        assertEquals(19754, firstOfMonth(19782))
        assertEquals(29, daysInMonth(19754))

        // 2025-02-01 = 20120 (non-leap year)
        assertEquals(20120, firstOfMonth(20135))
        assertEquals(28, daysInMonth(20120))

        // 2000-02-01 = 10988 (400-year leap year)
        assertEquals(29, daysInMonth(10988))

        // 2100-02-01 = 47513 (century non-leap year)
        assertEquals(28, daysInMonth(47513))

        // 2026-04-01 = 20544 (30-day month)
        assertEquals(20544, firstOfMonth(20573))
        assertEquals(30, daysInMonth(20544))
    }
}
