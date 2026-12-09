package vitapmate.features.attendance

import kotlin.test.Test
import kotlin.test.assertEquals
import vitapmate.core.AttendanceCourse
import vitapmate.core.ClassKind

private fun course(attended: Int, total: Int, safe: Boolean = true, canSkip: Int = 0, debarred: Boolean = false) =
    AttendanceCourse(
        "CSE1001.theory", "AP2026", "ETH", "CSE1001", "Course", ClassKind.THEORY, "PC", "Faculty",
        attended, total, total, attended, total, 0, 0.0, null, safe, canSkip, 0, "", debarred, null, null, "",
    )

class CalculatorTest {
    @Test
    fun standingOrdersDebarredFirst() {
        assertEquals(Standing.Debarred, course(0, 0, debarred = true).standing)
        assertEquals(Standing.NoClasses, course(0, 0).standing)
        assertEquals(Standing.Below, course(2, 4, safe = false).standing)
        assertEquals(Standing.Edge, course(3, 4, canSkip = 0).standing)
        assertEquals(Standing.Safe, course(9, 10, canSkip = 2).standing)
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
