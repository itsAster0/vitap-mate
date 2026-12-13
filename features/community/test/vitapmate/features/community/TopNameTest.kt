package vitapmate.features.community

import kotlin.test.Test
import kotlin.test.assertEquals

class TopNameTest {
    @Test
    fun triesSizesInDescendingOrderAndPicksFirstThatFits() {
        val tried = mutableListOf<Int>()
        val picked = topNameSize(
            longestWordFits = { size ->
                tried += size
                size <= 36
            },
            lines = { size -> if (size <= 30) 3 else 4 },
        )
        assertEquals(30, picked)
        assertEquals(listOf(44, 36, 30), tried)
    }

    @Test
    fun picksLargestWhenEverythingFits() {
        assertEquals(44, topNameSize({ true }, { 2 }))
    }

    @Test
    fun fallsBackTo24WhenNothingFits() {
        val tried = mutableListOf<Int>()
        val picked = topNameSize(
            longestWordFits = { size ->
                tried += size
                false
            },
            lines = { 6 },
        )
        assertEquals(24, picked)
        assertEquals(listOf(44, 36, 30, 24), tried)
    }

    @Test
    fun enforcesThreeLineMaximum() {
        assertEquals(24, topNameSize({ true }, { size -> if (size == 24) 3 else 4 }))
        assertEquals(36, topNameSize({ true }, { size -> if (size <= 36) 3 else 4 }))
    }
}
