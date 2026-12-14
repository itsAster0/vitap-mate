@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.vtop

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import vitapmate.core.WebSession
import vitapmate.observability.Log

private const val BLOCKED = "Your browser blocked the VTOP tab. Allow pop-ups for this site, then try again."

/**
 * VTOP on the web: a page can't frame VTOP or hand it the app's sign-in (a browser keeps each
 * site's cookies to itself), so VTOP opens in its own tab, where the student signs in on VTOP's
 * page and its downloads go to the browser's downloads like any site's. Opening needs a tap: a
 * browser blocks tabs opened without one.
 */
@Stable
internal class VtopWebBrowser : VtopBrowserController {
    override val progress = 0
    override val pageLoading = false
    override val busy = false

    /** Always: the screen's card stands in for the page, so no loading cover is drawn over it. */
    override val hasContent = true
    override var error by mutableStateOf<String?>(null)
        private set
    override val page: VtopPage? = null
    override val canStepBack = false
    override val reloading = false
    override var flow: String? = null
    override var dark = false
    override var compact = true
    override var desktop = false
    override var onVisit: (VtopPage) -> Unit = {}
    override var onPull: (Float) -> Unit = {}
    override var onPullEnd: (Float) -> Unit = {}

    private var startUrl: String? = null

    override fun open(session: WebSession) {
        startUrl = session.startUrl
    }

    /** Opens VTOP's start page in a new tab; [reload] is the same here, as each tap opens it afresh. */
    override fun home(reload: Boolean) = openTab(startUrl ?: VtopScripts.ORIGIN)

    override fun reload() = Unit

    override fun back(done: (Boolean) -> Unit) = done(false)

    /** VTOP's menu lives in its tab. */
    override fun pages(done: (List<VtopPage>) -> Unit) = done(emptyList())

    override fun openMenu(url: String) = openTab(url)

    override fun applyPreferences() = Unit

    override fun destroy() {
        startUrl = null
        error = null
    }

    private fun openTab(url: String) {
        val opened = openNewTab(url)
        error = if (opened) null else BLOCKED
        Log.info(VTOP_LOG_SRC, if (opened) "opened in tab" else "tab blocked", flow, mapOf("menu" to vtopUrlPath(url)))
    }
}

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun openNewTab(url: String): Boolean = js(
    """{
    var tab = window.open(url, '_blank');
    if (!tab) return false;
    tab.opener = null;
    return true;
  }""",
)
