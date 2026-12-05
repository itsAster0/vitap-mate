package vitapmate.data

import java.nio.file.Files
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class VtopCookiesTest {
    @Test
    fun storesMatchesAndPersistsCookiesAcrossReload() {
        val dir = Files.createTempDirectory("vtop-cookies-test").toFile()
        try {
            var now = 1_000_000L
            val jar = VtopCookies.Jar(nowMs = { now })
            jar.init(dir)

            jar.setCookies(
                "https://vtop.vitap.ac.in/vtop/login",
                listOf(
                    "JSESSIONID=abc123; Path=/vtop; HttpOnly; Secure",
                    "SERVERID=node1; Path=/; Domain=.vitap.ac.in; Max-Age=60",
                ),
            )
            assertEquals("JSESSIONID=abc123; SERVERID=node1", jar.cookie("https://vtop.vitap.ac.in/vtop/content"))
            // Secure cookie is excluded over plain HTTP; path-scoped JSESSIONID is excluded at root and /vtop2.
            assertEquals("SERVERID=node1", jar.cookie("http://vtop.vitap.ac.in/vtop/content"))
            assertEquals("SERVERID=node1", jar.cookie("https://vtop.vitap.ac.in/other"))
            assertEquals("SERVERID=node1", jar.cookie("https://vtop.vitap.ac.in/vtop2/content"))
            assertNull(jar.cookie("https://example.com/vtop/content"))

            // WebView sync formats Set-Cookie headers with attributes intact.
            val headers = jar.snapshot().map { it.toSetCookieHeader() }
            assertEquals(2, headers.size)
            assertEquals("JSESSIONID=abc123; Path=/vtop; Secure; HttpOnly", headers.first { it.startsWith("JSESSIONID=") })

            jar.flush()

            // Fresh Jar instance reloads persisted cookies from disk.
            val reloaded = VtopCookies.Jar(nowMs = { now })
            reloaded.init(dir)
            assertEquals("JSESSIONID=abc123; SERVERID=node1", reloaded.cookie("https://vtop.vitap.ac.in/vtop/content"))

            // Expired Max-Age cookie drops while session cookie remains.
            now += 61_000L
            assertEquals("JSESSIONID=abc123", reloaded.cookie("https://vtop.vitap.ac.in/vtop/content"))

            // Max-Age=0 deletes an existing cookie.
            reloaded.setCookies("https://vtop.vitap.ac.in/vtop/logout", listOf("JSESSIONID=; Path=/vtop; Max-Age=0"))
            assertNull(reloaded.cookie("https://vtop.vitap.ac.in/vtop/content"))

            // Merge from WebView header updates and persists.
            reloaded.mergeCookieHeader("https://vtop.vitap.ac.in/vtop/content", "JSESSIONID=web999; THEME=dark")
            assertEquals("JSESSIONID=web999; THEME=dark", reloaded.cookie("https://vtop.vitap.ac.in/vtop/content"))

            reloaded.clear()
            assertNull(reloaded.cookie("https://vtop.vitap.ac.in/vtop/content"))
        } finally {
            dir.deleteRecursively()
        }
    }
}
