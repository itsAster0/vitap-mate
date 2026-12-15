package vitapmate.features.faculty

import vitapmate.core.FacultyMember
import kotlin.test.Test
import kotlin.test.assertEquals

class FacultyFilterTest {
    private val asha = FacultyMember("70123", "Dr. Asha Rao", "AR", "Associate Professor", "SCOPE", "CB-214", "asha.rao@example.com")
    private val srinivas = FacultyMember("70456", "Kankanala Srinivas", "KS", "Professor", "SENSE", null, null)
    private val meera = FacultyMember("70789", "Dr. Meera Nair", "MN", "Professor", "SCOPE", null, null)
    private val all = listOf(asha, srinivas, meera)

    private fun found(query: String = "", school: String? = null) = filterFaculty(all, query, school)

    @Test
    fun everyFieldIsSearched() {
        listOf("asha", "70123", "associate", "cb-214", "ASHA.RAO@").forEach { assertEquals(listOf(asha), found(it), it) }
        assertEquals(listOf(srinivas), found("sense"))
    }

    @Test
    fun blankQueryKeepsEveryoneInOrder() {
        listOf("", "   ").forEach { assertEquals(all, found(it)) }
    }

    @Test
    fun wordsMatchInAnyOrderAndAcrossFields() {
        assertEquals(listOf(asha), found(" rao  asha "))
        assertEquals(listOf(meera), found("nair scope"))
        assertEquals(emptyList(), found("asha sense"))
    }

    @Test
    fun schoolNarrowsTheSearch() {
        assertEquals(listOf(asha, meera), found(school = "SCOPE"))
        assertEquals(listOf(meera), found("professor meera", "SCOPE"))
        assertEquals(emptyList(), found("asha", "SENSE"))
    }
}
