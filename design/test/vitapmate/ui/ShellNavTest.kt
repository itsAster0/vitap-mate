package vitapmate.ui

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse

class ShellNavTest {
    @Test
    fun communityDraftRedactsCodeInLogsAndToString() {
        val code = "CFVAHHL3"
        val route = Route.CommunityDraft(code)
        assertEquals(route, Route.parse(route.key))
        assertEquals("community.draft", route.logKey)
        assertFalse(code in route.logKey)
        assertFalse(code in route.toString())
    }
}
