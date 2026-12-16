package vitapmate.features.grades

import vitapmate.core.PlanCourse
import vitapmate.core.Semester
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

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

    @Test
    fun plannerStartsEmptyAndTogglesSemesterCourses() {
        val planner = Planner()
        assertTrue(planner.rows.isEmpty())

        // Loading when no semester courses are available leaves rows empty.
        planner.loadSemester()
        assertTrue(planner.rows.isEmpty())

        planner.semester = listOf(
            PlanCourse("CSE2001", "Data Structures", 4.0),
            PlanCourse("MAT1001", "Calculus", 3.0),
        )
        planner.loadSemester()
        assertEquals(listOf("CSE2001", "MAT1001"), planner.rows.map { it.code })
        assertEquals(listOf(4.0, 3.0), planner.rows.map { it.credits })

        planner.clear()
        assertTrue(planner.rows.isEmpty())
    }

    @Test
    fun plannerAllowsRemovingLastCourseAndAddingAgain() {
        val planner = Planner()
        planner.add()
        planner.add()
        assertEquals(2, planner.rows.size)

        val firstId = planner.rows[0].id
        val secondId = planner.rows[1].id
        planner.update(secondId) { it.copy(credits = 3.0, grade = "S") }
        assertEquals(3.0, planner.rows[1].credits)
        assertEquals("S", planner.rows[1].grade)

        planner.remove(firstId)
        assertEquals(1, planner.rows.size)
        planner.remove(secondId)
        assertTrue(planner.rows.isEmpty())

        planner.add()
        assertEquals(1, planner.rows.size)
        assertTrue(planner.rows[0].id > secondId)
    }
}
