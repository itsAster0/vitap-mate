package vitapmate.features.community

import kotlin.test.Test
import kotlin.test.assertEquals

class ProjectVotesTest {
    @Test
    fun formatsUpvoteCountsCompactly() {
        assertEquals("0", formatUpvoteCount(0u))
        assertEquals("1", formatUpvoteCount(1u))
        assertEquals("999", formatUpvoteCount(999u))
        assertEquals("1k", formatUpvoteCount(1000u))
        assertEquals("1.2k", formatUpvoteCount(1240u))
        assertEquals("9.9k", formatUpvoteCount(9950u))
        assertEquals("10k", formatUpvoteCount(10000u))
        assertEquals("24k", formatUpvoteCount(24800u))
    }

    @Test
    fun accessibilityLabelsCoverActiveInactiveAndDraft() {
        assertEquals("Upvote Notes, 0 upvotes", upvoteAccessibilityLabel("Notes", 0u, upvoted = false, enabled = true))
        assertEquals("Remove upvote from Notes, 1 upvote", upvoteAccessibilityLabel("Notes", 1u, upvoted = true, enabled = true))
        assertEquals("Notes, 5 upvotes", upvoteAccessibilityLabel("Notes", 5u, upvoted = false, enabled = false))
    }
}
