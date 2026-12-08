package vitapmate.ui

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class DiscordIconTest {
    @Test
    fun acceptsValidDiscordInviteUrlsAndTrimsWhitespace() {
        assertEquals("https://discord.gg/vitapmate", safeDiscordUrl("https://discord.gg/vitapmate"))
        assertEquals("https://discord.gg/abc123", safeDiscordUrl("  https://discord.gg/abc123\n"))
        assertEquals("https://discord.gg/abc123/", safeDiscordUrl("https://discord.gg/abc123/"))
        assertEquals("https://discord.gg/abc123?event=1", safeDiscordUrl("https://discord.gg/abc123?event=1"))
        assertEquals("https://discord.com/invite/abc_123-xy", safeDiscordUrl("https://discord.com/invite/abc_123-xy"))
        assertEquals("https://discordapp.com/invite/abc123", safeDiscordUrl("https://discordapp.com/invite/abc123"))
    }

    @Test
    fun rejectsNullClearedOrUnsafeUrls() {
        val bad = listOf(
            null,
            "",
            "   ",
            "https://discord.gg/",
            "https://discord.com/invite/",
            "https://discordapp.com/invite/",
            "https://discord.gg/a/b",
            "https://discord.gg/abc#frag",
            "https://discord.gg/@evil.example",
            "http://discord.gg/abc123",
            "javascript:alert(1)",
            "https://evil.example/discord.gg/abc123",
            "https://discord.gg/abc 123",
        )
        bad.forEach { raw ->
            assertNull(safeDiscordUrl(raw), "expected null for: $raw")
        }
    }
}
