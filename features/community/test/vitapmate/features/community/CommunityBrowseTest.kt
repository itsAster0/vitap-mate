package vitapmate.features.community

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import vitapmate.core.CommunityPage
import vitapmate.core.CommunityProject
import vitapmate.core.CommunityRow
import vitapmate.core.CommunitySection
import kotlin.test.Test
import kotlin.test.assertEquals

class CommunityBrowseTest {
    private fun project(
        id: String,
        name: String = id,
        maker: String = "someone",
        description: String = "",
        kind: String = "App",
        host: String = "site.example",
        upvotes: UInt = 0u,
    ) = CommunityProject(
        id = id, name = name, maker = maker, description = description, kindLabel = kind, openLabel = "Open",
        url = "https://$host", openUrl = "https://$host", host = host, sourceUrl = null, sourceOpenUrl = null,
        icon = null, initial = "X", variant = 0, tint = null, upvotes = upvotes,
    )

    private fun page(top: CommunityProject?, vararg sections: List<List<CommunityProject>>) = CommunityPage(
        title = "", top = top, sections = sections.map { rows -> CommunitySection(null, rows.map(::CommunityRow)) },
        apply = null, showOnMore = false, more = emptyList(),
    )

    private val notes = project("notes", "Campus Notes", "Asha", "Share PDFs with friends", "App", "notes.example", 3u)
    private val mess = project("mess", "mess menu", "Ravi K", "What is for lunch", "Website", "food.example", 9u)
    private val cgpa = project("cgpa", "CGPA Planner (beta)", "Asha", "Plan grades in C++", "Tool", "plan.example", 3u)
    private val all = listOf(notes, mess, cgpa)

    private fun ids(
        query: String = "",
        kind: String? = null,
        sort: CommunitySort = CommunitySort.Default,
        projects: List<CommunityProject> = all,
    ) = filterAndSortProjects(projects, query, kind, sort).map { it.id }

    @Test
    fun allProjectsPutsTopFirstInPageOrderWithoutRepeats() {
        val (a, b, c) = listOf(project("a"), project("b"), project("c"))
        val d = project("d")
        assertEquals(listOf("c", "a", "b", "d"), allProjects(page(c, listOf(listOf(a, b)), listOf(listOf(c), listOf(d, a)))).map { it.id })
        assertEquals(listOf("a"), allProjects(page(null, listOf(listOf(a)))).map { it.id })
        assertEquals(emptyList(), allProjects(page(null)))
    }

    @Test
    fun kindsAreDistinctInFixedOrderWithUnknownOnesLast() {
        val kinds = listOf("Game", "Project", "Tool", "App", "Bot", "Website", "App").mapIndexed { i, k -> project("$i", kind = k) }
        assertEquals(listOf("App", "Website", "Tool", "Project", "Game", "Bot"), availableKinds(kinds))
        assertEquals(listOf("Tool"), availableKinds(listOf(cgpa)))
        assertEquals(emptyList(), availableKinds(emptyList()))
    }

    @Test
    fun searchLooksInEveryFieldAndNeedsEveryWord() {
        val expected = mapOf(
            "" to listOf("notes", "mess", "cgpa"),
            "  \t " to listOf("notes", "mess", "cgpa"),
            "CAMPUS" to listOf("notes"),
            "lunch" to listOf("mess"),
            "asha" to listOf("notes", "cgpa"),
            "website" to listOf("mess"),
            "food.ex" to listOf("mess"),
            "  asha \n planner " to listOf("cgpa"),
            "asha lunch" to emptyList(),
            "c++" to listOf("cgpa"),
            "(beta)" to listOf("cgpa"),
            ".*" to emptyList(),
        )
        expected.forEach { (query, found) -> assertEquals(found, ids(query), "query '$query'") }
    }

    @Test
    fun kindFilterCombinesWithSearch() {
        assertEquals(listOf("cgpa"), ids(kind = "Tool"))
        assertEquals(listOf("notes"), ids("asha", kind = "App"))
        assertEquals(emptyList(), ids("lunch", kind = "App"))
        assertEquals(emptyList(), ids(kind = "Project"))
    }

    @Test
    fun mostUpvotedUsesLiveCountsAndKeepsPageOrderOnTies() {
        assertEquals(listOf("mess", "notes", "cgpa"), ids(sort = CommunitySort.MostUpvoted))
        val live = filterAndSortProjects(all, "", null, CommunitySort.MostUpvoted) { if (it.id == "cgpa") 10u else it.upvotes }
        assertEquals(listOf("cgpa", "mess", "notes"), live.map { it.id })
    }

    @Test
    fun nameSortIgnoresCaseAndKeepsPageOrderOnTies() {
        assertEquals(listOf("notes", "cgpa", "mess"), ids(sort = CommunitySort.Name))
        val same = listOf(project("2", "beta"), project("1", "Beta"), project("3", "alpha"))
        assertEquals(listOf("3", "2", "1"), ids(sort = CommunitySort.Name, projects = same))
    }

    @Test
    fun highlightRangesCoverEveryWordAndMergeWhenTheyTouch() {
        data class Case(val text: String, val query: String, val ranges: List<IntRange>)
        listOf(
            Case("Campus Notes", "", emptyList()),
            Case("Campus Notes", "  \n", emptyList()),
            Case("", "notes", emptyList()),
            Case("Campus Notes", "xyz", emptyList()),
            Case("Campus Notes", "NOTE", listOf(7..10)),
            Case("banana bread", "b", listOf(0..0, 7..7)),
            Case("Campus Notes", "notes campus", listOf(0..5, 7..11)),
            Case("Campus", "camp mpus", listOf(0..5)),
            Case("Campus", "cam pus", listOf(0..5)),
            Case("Campus", "campus amp", listOf(0..5)),
            Case("aaaa", "aa", listOf(0..3)),
            Case("Campus", "cam cam CAM", listOf(0..2)),
            Case("Learn C++ now", "c++", listOf(6..8)),
            Case("a (test) b", "(test)", listOf(2..7)),
            Case("a.b", ".", listOf(1..1)),
            Case("İİ notes", "notes", listOf(3..7)),
        ).forEach { (text, query, ranges) -> assertEquals(ranges, findHighlightRanges(text, query), "'$query' in '$text'") }
    }

    @Test
    fun highlightedTextKeepsTheTextAndStylesEachMatch() {
        val ranges = findHighlightRanges("Campus Notes", "notes camp")
        val marked = highlightedText(AnnotatedString("Campus Notes"), ranges, Color.Black, FontWeight.Bold)
        assertEquals("Campus Notes", marked.text)
        assertEquals(listOf(0 to 4, 7 to 12), marked.spanStyles.map { it.start to it.end })
        assertEquals(setOf(SpanStyle(color = Color.Black, fontWeight = FontWeight.Bold)), marked.spanStyles.map { it.item }.toSet())
    }

    @Test
    fun makerLineShiftsItsMatchesAndShowsTheHostOnlyWhenMatched() {
        data class Case(val query: String, val line: String, val marked: List<String>)
        listOf(
            Case("", "by Asha", emptyList()),
            Case("lunch", "by Asha", emptyList()),
            Case("by", "by Asha", emptyList()),
            Case("asha", "by Asha", listOf("Asha")),
            Case("notes", "by Asha · notes.example", listOf("notes")),
            Case("example ash", "by Asha · notes.example", listOf("Ash", "example")),
            Case("a", "by Asha · notes.example", listOf("A", "a", "a")),
        ).forEach { (query, line, marked) ->
            val (text, ranges) = makerHighlight("Asha", "notes.example", query)
            assertEquals(line, text, "'$query'")
            assertEquals(marked, ranges.map(text::substring), "'$query'")
        }
    }

    @Test
    fun rangesAreCutToWhatEachLineShows() {
        assertEquals(3..5, (3..5).onLine(0, 10))
        assertEquals(3..4, (3..9).onLine(0, 5))
        assertEquals(5..9, (3..9).onLine(5, 12))
        assertEquals(5..7, (3..9).onLine(5, 8))
        assertEquals(4..4, (4..4).onLine(4, 5))
        assertEquals(null, (3..5).onLine(6, 10))
        assertEquals(null, (6..8).onLine(0, 6))
        assertEquals(null, (0..2).onLine(0, 0))
    }
}
