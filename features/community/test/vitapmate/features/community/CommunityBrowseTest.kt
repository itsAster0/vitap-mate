package vitapmate.features.community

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
}
