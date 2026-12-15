package vitapmate.features.attendance

import kotlin.test.Test
import kotlin.test.assertEquals
import vitapmate.core.CourseOdPending

class OdDisplayTest {
    @Test
    fun noteShowsThePercentageBesideThePendingCount() {
        assertEquals("2 OD pending · 85.7% with OD", odPendingNote(CourseOdPending("CSE2007.theory", 2, "85.7")))
    }
}
