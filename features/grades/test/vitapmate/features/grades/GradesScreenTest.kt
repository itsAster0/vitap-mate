package vitapmate.features.grades

import vitapmate.core.Semester
import kotlin.test.Test
import kotlin.test.assertEquals

class GradesScreenTest {
    private fun sem(id: String) = Semester(id, id, id, "", "")

    @Test
    fun defaultGradesSemesterPicksSecondToLastChronologically() {
        val three = listOf(sem("AP2026271"), sem("AP2025264"), sem("AP2025261"))
        assertEquals("AP2025264", defaultGradesSemester(three, "AP2026271"))
        assertEquals("AP2025264", defaultGradesSemester(three, "AP2025261"))

        val two = listOf(sem("AP2026272"), sem("AP2025264"))
        assertEquals("AP2025264", defaultGradesSemester(two, "AP2026272"))
    }

    @Test
    fun defaultGradesSemesterFallsBackForSingleOrEmptyList() {
        val one = listOf(sem("AP2026271"))
        assertEquals("AP2026271", defaultGradesSemester(one, "AP2026271"))
        assertEquals("AP2026271", defaultGradesSemester(one, null))

        assertEquals("AP2026271", defaultGradesSemester(emptyList(), "AP2026271"))
        assertEquals("", defaultGradesSemester(emptyList(), null))
    }
}
