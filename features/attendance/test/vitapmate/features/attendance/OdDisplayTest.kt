package vitapmate.features.attendance

import kotlin.test.Test
import kotlin.test.assertEquals

class OdDisplayTest {
    @Test
    fun pendingOdIsCappedAtSessionsStillAbsent() {
        // 5 of 6 attended, 1 marked: shows as 1 pending (100% with OD inline).
        assertEquals(1, cappedPendingOd(marks = 1, sessionsAttended = 5, sessionsHeld = 6))
        // OD already posted into the summary (6 of 6) but the mark not yet
        // reconciled: nothing pending, never counted twice.
        assertEquals(0, cappedPendingOd(marks = 1, sessionsAttended = 6, sessionsHeld = 6))
        // More marks than absences (stale marks): capped at the absences.
        assertEquals(2, cappedPendingOd(marks = 3, sessionsAttended = 4, sessionsHeld = 6))
        assertEquals(0, cappedPendingOd(marks = 0, sessionsAttended = 5, sessionsHeld = 6))
        assertEquals(0, cappedPendingOd(marks = 1, sessionsAttended = 0, sessionsHeld = 0))
    }

    @Test
    fun noteShowsCalculatedFigureBesidePendingCount() {
        // Headline stays VTOP's figure (84%); the note carries the with-OD one.
        assertEquals("1 OD pending · 100% with OD", odPendingNote(1, "100%"))
        assertEquals("2 OD pending · 86% with OD", odPendingNote(2, "86%"))
    }
}
