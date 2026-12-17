package vitapmate.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import kotlin.test.Test
import kotlin.test.assertEquals

class HighlightedTextTest {
    @Test
    fun searchTokensSplitAtAnyWhitespace() {
        assertEquals(listOf("asha", "c++", "x"), searchTokens("  asha \n c++\tx "))
        assertEquals(emptyList(), searchTokens(" \t"))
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
    fun rangesMergeInAnyOrderAndShift() {
        assertEquals(emptyList(), emptyList<IntRange>().mergeRanges())
        assertEquals(listOf(0..3, 5..9), listOf(7..9, 2..3, 5..8, 0..1, 6..6).mergeRanges())
        assertEquals(listOf(3..4, 9..9), listOf(0..1, 6..6).shiftedBy(3))
    }

    @Test
    fun highlightedTextKeepsTheTextAndStylesEachRange() {
        // Scattered letters, as a fuzzy match gives them, and whole words.
        listOf(listOf(0..0, 2..3, 11..11), findHighlightRanges("Campus Notes", "notes camp")).forEach { ranges ->
            val marked = highlightedText("Campus Notes", ranges, Color.Black, FontWeight.Bold)
            assertEquals("Campus Notes", marked.text)
            assertEquals(ranges, marked.spanStyles.map { it.start..<it.end })
            assertEquals(setOf(SpanStyle(color = Color.Black, fontWeight = FontWeight.Bold)), marked.spanStyles.map { it.item }.toSet())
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
