package vitapmate.ui

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class DiscordIconTest {
    @Test
    fun acceptsValidDiscordInviteUrlsAndTrimsWhitespace() {
        assertEquals("https://discord.gg/vitapmate", safeDiscordUrl("https://discord.gg/vitapmate", fallback = ""))
        assertEquals("https://discord.gg/abc123", safeDiscordUrl("  https://discord.gg/abc123\n", fallback = ""))
        assertEquals("https://discord.com/invite/abc123", safeDiscordUrl("https://discord.com/invite/abc123", fallback = ""))
        assertEquals("https://discordapp.com/invite/abc123", safeDiscordUrl("https://discordapp.com/invite/abc123", fallback = ""))
    }

    @Test
    fun rejectsUnsafeOrNonDiscordUrls() {
        val bad = listOf(
            null,
            "",
            "   ",
            "https://discord.gg/",
            "https://discord.com/invite/",
            "https://discordapp.com/invite/",
            "http://discord.gg/abc123",
            "javascript:alert(1)",
            "https://evil.example/discord.gg/abc123",
            "https://discord.gg/abc 123",
        )
        bad.forEach { raw ->
            assertNull(safeDiscordUrl(raw, fallback = ""), "expected null for: $raw")
        }
    }

    @Test
    fun fallsBackWhenRawIsNullOrInvalid() {
        val fallback = "https://discord.gg/default-server"
        assertEquals(fallback, safeDiscordUrl(null, fallback = fallback))
        assertEquals(fallback, safeDiscordUrl("http://discord.gg/insecure", fallback = fallback))
        assertEquals("https://discord.gg/live", safeDiscordUrl("https://discord.gg/live", fallback = fallback))
        assertNull(safeDiscordUrl(null, fallback = "https://example.com/not-discord"))
    }
}
