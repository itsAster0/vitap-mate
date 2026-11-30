package vitapmate.features.login

import kotlin.test.Test
import kotlin.test.assertEquals

class GmailLinksTest {
    @Test
    fun linksNeverGoToTheGmailApp() {
        assertEquals(
            listOf("org.mozilla.firefox", "com.brave.browser"),
            browsersFor("org.mozilla.firefox", listOf("com.google.android.gm", "org.mozilla.firefox", "com.brave.browser")),
        )
        assertEquals(
            listOf("org.mozilla.firefox"),
            browsersFor("com.google.android.gm", listOf("com.google.android.gm", "com.android.chrome", "org.mozilla.firefox")),
        )
        // No default set: Android answers with its chooser; Chrome was already tried first.
        assertEquals(
            listOf("com.brave.browser"),
            browsersFor("android", listOf("android", "com.android.chrome", "com.brave.browser")),
        )
        assertEquals(emptyList(), browsersFor("com.google.android.gm", listOf("com.google.android.gm")))
        assertEquals(emptyList(), browsersFor(null, emptyList()))
    }
}
