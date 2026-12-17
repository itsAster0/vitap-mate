package vitapmate.features.faculty

import vitapmate.core.FacultyMember
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull

class FacultyFilterTest {
    private val asha = FacultyMember("70123", "Dr. Asha Rao", "AR", "Associate Professor", "SCOPE", "CB-214", "asha.rao@example.com")
    private val srinivas = FacultyMember("70456", "Kankanala Srinivas", "KS", "Professor", "SENSE", null, null)
    private val meera = FacultyMember("70789", "Dr. Meera Nair", "MN", "Professor", "SCOPE", null, null)
    private val all = listOf(asha, srinivas, meera)

    private fun member(name: String, id: String = name, designation: String = "", school: String = "", cabin: String? = null, email: String? = null) =
        FacultyMember(id, name, "X", designation, school, cabin, email)

    private fun found(query: String = "", school: String? = null) = FacultyIndex(all).search(query, school).map { it.member }

    private fun names(query: String, vararg names: String) = FacultyIndex(names.map { member(it, id = "x") }).search(query, null).map { it.member.name }

    /** What [query] marks in each field of the only member it finds in [members]. */
    private fun marked(query: String, vararg members: FacultyMember = all.toTypedArray()): Map<FacultyField, List<String>> {
        val match = FacultyIndex(members.toList()).search(query, null).single()
        return FacultyField.entries.associateWith { field -> match.marksIn(field).map { field.of(match.member)!!.substring(it) } }.filterValues { it.isNotEmpty() }
    }

    @Test
    fun everyFieldIsSearched() {
        listOf("asha", "70123", "associate", "cb-214", "ASHA.RAO@").forEach { assertEquals(listOf(asha), found(it), it) }
        assertEquals(listOf(srinivas), found("sense"))
    }

    @Test
    fun blankQueryKeepsEveryoneInOrderAndMarksNothing() {
        listOf("", "   ", ".").forEach { query ->
            assertEquals(all.map { FacultyMatch(it) }, FacultyIndex(all).search(query, null), "'$query'")
        }
        assertEquals(emptyList(), FacultyIndex(emptyList()).search("asha", null))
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
        assertEquals(emptyList(), found("ahsa", "SENSE"))
    }

    @Test
    fun oneNameIsFoundHoweverItIsTyped() {
        val cases = mapOf(
            "Dr. Asha Rao" to listOf(
                "asha rao", "dr asha", "dr. asha", "Dr.Asha Rao", "prof asha", "rao asha", "asharao", "rao.asha", "asha r", "a rao", "ar",
                "ahsa", "ash", "asah rao", "roa",
            ),
            "Dr. Bileesh P Babu" to listOf("b p babu", "b.p. babu", "bpb", "bp babu", "bilesh", "bileehs", "babu bilesh", "bileesh babu", "b babu"),
            "Kankanala Srinivas" to listOf(
                "k srinivas", "k.srinivas", "ks", "KS", "srinvas", "srinivsa", "sreenivas", "srnvs", "nivas", "kanknala", "kanknal", "kan kanala srinivas",
                "kanknala srinvas", "ksrinivas",
            ),
            "Dr. P.K. Babu" to listOf("pk babu", "p.k. babu", "p k babu", "pkbabu", "babu pk", "babu p.k."),
            "PK Babu" to listOf("pk babu", "p.k. babu", "p k babu"),
            "Prasanna Kumar Babu" to listOf("pk babu", "p.k. babu", "p k babu"),
        )
        for ((name, queries) in cases) for (query in queries) assertEquals(listOf(name), names(query, name, "Meera Nair"), "'$query'")
    }

    @Test
    fun unrelatedNamesAreNotFound() {
        val cases = mapOf(
            "ha" to "Asha Rao", // Two letters only start a word.
            "har" to "Asha Rao", // Not across two words.
            "ravi" to "Rani Sharma",
            "asha" to "Usha Nair",
            "ramesh" to "Suresh Kumar",
            "kumar" to "Kamal Nath",
            "ashok" to "Asha Kumar",
            "rao" to "Ram Das",
            "xyz" to "Kankanala Srinivas",
            "k srinivas" to "Meera Srinivas",
            "k.srinivas" to "Meera Srinivas",
            "s srinivas" to "Kankanala Srinivas", // Each word needs its own.
            "srinivas rao" to "Kankanala Srinivas",
            "sk" to "Kankanala Srinivas",
        )
        for ((query, name) in cases) assertEquals(emptyList(), names(query, name), "'$query' in '$name'")
        // Codes are found by any part, but a near miss is another room or person.
        val member = member("Asha", "70123", "Assistant Professor Senior Grade 1", "SCOPE", "CB-214", "asha@example.com")
        listOf("70132", "cb241", "ashaa@", "grace", "p", "2 4").forEach { assertEquals(emptyList(), FacultyIndex(listOf(member)).search(it, null), it) }
    }

    @Test
    fun codesIgnoreSpacingAndPunctuation() {
        listOf("cb214", "CB-214", "cb 214", "cb2", "cb 2", "214", "b-214").forEach { assertEquals(listOf(asha), found(it), it) }
        listOf("cb214", "cb-214", "cb 214").forEach { assertEquals(mapOf(FacultyField.Cabin to listOf("CB-214")), marked(it), it) }
    }

    @Test
    fun bestMatchesComeFirst() {
        val ranked = listOf(
            member("Zara Sen"), // the word
            member("Yash Senthil"), // its start
            member("Xavier Arsene"), // a part
            member("Walter Das", school = "SENSE"), // another field
            member("Vikram Roy", email = "sen@example.com"),
            member("Sunil E Nair"), // initials
            member("Uma Sena Sne"), // start, though it also has a typo
        )
        val expected = listOf("Zara Sen", "Uma Sena Sne", "Yash Senthil", "Xavier Arsene", "Vikram Roy", "Walter Das", "Sunil E Nair")
        assertEquals(expected, FacultyIndex(ranked.sortedBy { it.name }).search("sen", null).map { it.member.name })
        assertEquals(listOf("Srinivas A", "Srinivasan B", "Srinvas C"), names("srinivas", "Srinvas C", "Srinivasan B", "Srinivas A"))
        assertEquals(listOf("K Srinivas", "Kankanala Srinivas"), names("k srinivas", "Kankanala Srinivas", "K Srinivas"))
    }

    @Test
    fun tiesKeepTheDirectoryOrder() {
        assertEquals(listOf("Rao B", "Asha Rao", "Rao A"), names("rao", "Rao B", "Asha Rao", "Rao A"))
    }

    @Test
    fun titlesAreOptionalNextToAName() {
        assertEquals(listOf("Dr. Asha Rao", "Asha Nair"), names("dr asha", "Asha Nair", "Dr. Asha Rao", "Dr. Meera"))
        assertEquals(listOf("M S Rao", "Asha Rao"), names("ms rao", "Asha Rao", "M S Rao"))
        // Alone, a title is a word like any other, and an unfinished one isn't a name.
        assertEquals(listOf("Drishya", "Dr. Asha"), names("dr", "Dr. Asha", "Drishya", "Meera"))
        assertEquals(listOf("Deepa"), names("d", "Dr. Asha", "Deepa"))
    }

    @Test
    fun marksShowWhatMatched() {
        val name = FacultyField.Name
        val cases = mapOf(
            "rao asha" to mapOf(name to listOf("Asha", "Rao")),
            "asharao" to mapOf(name to listOf("Asha", "Rao")),
            "dr rao" to mapOf(name to listOf("Dr", "Rao")),
            "as" to mapOf(name to listOf("As"), FacultyField.Designation to listOf("As")),
            "ahsa" to mapOf(name to listOf("Asha")),
            "ks" to mapOf(name to listOf("K", "S")),
            "k srinivas" to mapOf(name to listOf("K", "Srinivas")),
            "kanknal" to mapOf(name to listOf("Kankanal")),
            "nivas" to mapOf(name to listOf("nivas")),
            "srnvs" to mapOf(name to listOf("Sr", "n", "v", "s")),
            "nair scope" to mapOf(name to listOf("Nair"), FacultyField.School to listOf("SCOPE")),
            "asociate" to mapOf(FacultyField.Designation to listOf("Associate")),
            "70456" to mapOf(FacultyField.EmpId to listOf("70456")),
            "asha.rao@ex" to mapOf(FacultyField.Email to listOf("asha.rao@ex")),
            // The name alone already shows why, so the email stays hidden.
            "asha" to mapOf(name to listOf("Asha")),
        )
        for ((query, marks) in cases) assertEquals(marks, marked(query), "'$query'")
        assertEquals(mapOf(name to listOf("P.K", "Babu")), marked("pk babu", member("Dr. P.K. Babu")))
        assertEquals(mapOf(name to listOf("B", "P", "Babu")), marked("b p babu", member("Dr. Bileesh P Babu")))
    }

    @Test
    fun marksStayInsideTheTextAndApart() {
        val odd = listOf(member("İpek Ğül-Öz", cabin = "—"), member("", id = ""), member("...", email = "@"), member("O'Brien, J.", cabin = "AB2 / 304"))
        val queries = listOf("a", "as", "ipek", "İpek", "ğül öz", "gulöz", "obrien", "o'brian", "ab2304", "ab 304", "304", "dr", "professor scope", "😀", "ja 2")
        for (query in queries) for (match in FacultyIndex(all + odd).search(query, null)) for (field in FacultyField.entries) {
            val marks = match.marksIn(field)
            val text = field.of(match.member).orEmpty()
            assertEquals(marks, marks.filter { !it.isEmpty() && it.first >= 0 && it.last < text.length }, "'$query' in '$text'")
            marks.zipWithNext { a, b -> assertEquals(true, a.last + 1 < b.first, "'$query' in '$text'") }
        }
    }

    @Test
    fun linesShiftTheirMarksAndShowHiddenFieldsOnlyWhenMatched() {
        fun lines(query: String, member: FacultyMember = asha) = FacultyIndex(listOf(member)).search(query, null).single().let { listOf(it.about, it.hidden) }
            .map { (line, marks) -> line to marks.map(line::substring) }
        val about = "Associate Professor · SCOPE"
        assertEquals(listOf(about to emptyList(), "" to emptyList()), lines(""))
        assertEquals(listOf(about to listOf("Professor", "SCOPE"), "" to emptyList()), lines("scope professor"))
        assertEquals(listOf(about to emptyList(), "70123" to listOf("70123")), lines("70123"))
        assertEquals(listOf(about to emptyList(), "70123 · asha.rao@example.com" to listOf("123", "example")), lines("123 example"))
        assertEquals(listOf("SCOPE" to listOf("SCOPE"), "" to emptyList()), lines("scope", asha.copy(designation = " ")))
        assertEquals(listOf("" to emptyList(), "" to emptyList()), lines("asha", member("Asha")))
    }

    @Test
    fun typosAreLimitedByLength() {
        val cases = mapOf(
            ("ahsa" to "asha") to WordTypo(1, 4),
            ("roa" to "rao") to WordTypo(1, 3),
            ("mera" to "meera") to WordTypo(1, 5),
            ("raoo" to "rao") to WordTypo(1, 3),
            ("kumer" to "kumar") to WordTypo(1, 5),
            ("bilesh" to "bileesh") to WordTypo(1, 7),
            ("srinvas" to "srinivasan") to WordTypo(1, 8),
            ("sandeep" to "sandip") to WordTypo(2, 6),
            ("rinivsa" to "srinivas") to WordTypo(2, 8),
        )
        for ((words, typo) in cases) assertEquals(typo, findTypo(words.first, words.second), "$words")
        listOf("ab" to "ba", "rao" to "rai", "ravi" to "rani", "asha" to "usha", "ramesh" to "suresh", "kamal" to "kumar", "asahr" to "asha").forEach { (typed, word) ->
            assertNull(findTypo(typed, word), "$typed, $word")
        }
        assertNotNull(findTypo("grace", "grade"))
        assertNull(findTypo("grace", "grade", anyLetter = false))
        assertEquals(listOf(0, 1, 3, 5, 7), scatteredLetters("srnvs", "srinivas"))
        listOf("srns" to "srinivas", "rnivs" to "srinivas", "ksvas" to "kankanalasrinivas").forEach { (typed, word) -> assertNull(scatteredLetters(typed, word), typed) }
    }
}
