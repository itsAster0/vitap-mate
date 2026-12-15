package vitapmate.features.attendance

import kotlin.test.Test
import kotlin.test.assertEquals

class OdDisplayTest {
    @Test
    fun noteShowsCalculatedFigureBesidePendingCount() {
        // Headline stays VTOP's figure (84%); the note carries the with-OD one.
        assertEquals("1 OD pending · 100% with OD", odPendingNote(1, "100%"))
        assertEquals("2 OD pending · 86% with OD", odPendingNote(2, "86%"))
    }
}
