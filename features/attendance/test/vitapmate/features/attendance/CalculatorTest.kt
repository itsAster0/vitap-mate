package vitapmate.features.attendance

import kotlin.test.Test
import kotlin.test.assertEquals
import vitapmate.domain.AttendanceCourse
import vitapmate.domain.ClassKind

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
}
