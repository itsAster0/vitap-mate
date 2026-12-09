package vitapmate.features.vtop

import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.async
import platform.Foundation.NSDate
import platform.Foundation.NSDefaultRunLoopMode
import platform.Foundation.NSRunLoop
import platform.Foundation.NSURL
import platform.Foundation.dateWithTimeIntervalSinceNow
import platform.Foundation.runMode
import platform.UIKit.UIColor
import vitapmate.data.AppScope
import vitapmate.platform.nanoTime

private const val PAGE = """
<html><head></head><body>
<div id="expandedSideBar"><div class="accordion-item"><h2 class="accordion-header">Academics</h2>
<a data-url="academics/marks">Marks</a><a data-url="academics/grades"> My  Grades </a></div></div>
<script>function home() {}</script>
</body></html>
"""

/** A real web view over a stand-in for VTOP's page, at VTOP's address but never loaded from it. */
class VtopIosBrowserTest {
    private var loginPages = 0
    private var signedIn = 0
    private var lost = 0
    private val browser = VtopIosBrowser({ loginPages++ }, { signedIn++ }, { lost++ })

    @AfterTest fun destroy() = browser.destroy()

    private fun until(what: String, done: () -> Boolean) {
        // WebKit can take long to start on a busy machine.
        val end = nanoTime() + 60_000_000_000
        while (!done()) {
            assertTrue(nanoTime() < end, "timed out: $what (progress ${browser.progress}, lost $lost, ${browser.error})")
            NSRunLoop.currentRunLoop.runMode(NSDefaultRunLoopMode, NSDate.dateWithTimeIntervalSinceNow(0.02))
        }
    }

    private fun show(path: String) {
        browser.create(UIColor.whiteColor).loadHTMLString(PAGE, NSURL.URLWithString(VtopScripts.ORIGIN + path))
        until("load") { !browser.pageLoading }
    }

    private fun back(): Boolean {
        var handled: Boolean? = null
        browser.back { handled = it }
        until("back") { handled != null }
        return handled == true
    }

    private fun ask(script: String): Any? {
        var answer: Pair<Any?, Unit>? = null
        browser.view!!.evaluateJavaScript(script) { result, _ -> answer = result to Unit }
        until("script") { answer != null }
        return answer?.first
    }

    @Test fun menuPagesOpenAndStepBack() {
        show("/vtop/content")
        until("signed in") { signedIn > 0 }
        assertTrue(browser.hasContent)

        var pages: List<VtopPage>? = null
        browser.pages { pages = it }
        until("pages") { pages != null }
        assertEquals(listOf(VtopPage("academics/marks", "Marks", "Academics"), VtopPage("academics/grades", "My Grades", "Academics")), pages)

        browser.openMenu("academics/marks")
        until("marks") { browser.page?.title == "Marks" }
        browser.openMenu("academics/grades")
        until("grades") { browser.page?.title == "My Grades" }
        assertTrue(browser.canStepBack)
        assertTrue(back())
        assertEquals("Marks", browser.page?.title)
        assertFalse(browser.canStepBack)
        assertFalse(back())
        assertEquals(0, loginPages)
    }

    @Test fun preferencesAreThereBeforeThePage() {
        browser.dark = true
        browser.desktop = true
        show("/vtop/content")
        assertEquals("STYLE", ask("document.getElementById('dark-mode-style').tagName"))
        assertTrue("Macintosh" in ask("navigator.userAgent") as String)
        browser.dark = false
        browser.desktop = false
        browser.applyPreferences()
        assertNull(ask("document.getElementById('dark-mode-style')?.tagName"))
        assertFalse("Macintosh" in ask("navigator.userAgent") as String)
    }

    @Test fun loginPageIsReported() {
        show("/vtop/login")
        assertEquals(1, loginPages)
        assertEquals(0, signedIn)
    }

    @Test fun clearingTheCacheWaitsForWebKit() {
        val start = nanoTime()
        val clearing = AppScope.async(Dispatchers.IO) { WebKitCache.clear() }
        until("clear") { clearing.isCompleted }
        // Giving up takes 5 seconds.
        assertTrue(nanoTime() - start < 4_500_000_000)
    }
}
