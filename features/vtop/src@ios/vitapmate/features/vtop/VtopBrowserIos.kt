@file:OptIn(ExperimentalForeignApi::class, BetaInteropApi::class, ExperimentalNativeApi::class)

package vitapmate.features.vtop

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlin.experimental.ExperimentalNativeApi
import kotlin.math.abs
import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.ObjCAction
import kotlinx.cinterop.ObjCSignatureOverride
import kotlinx.cinterop.useContents
import platform.CoreGraphics.CGRectMake
import platform.Foundation.NSError
import platform.Foundation.NSHTTPURLResponse
import platform.Foundation.NSNumber
import platform.Foundation.NSSelectorFromString
import platform.Foundation.NSURL
import platform.Foundation.NSURLErrorBadServerResponse
import platform.Foundation.NSURLErrorCancelled
import platform.Foundation.NSURLErrorCannotConnectToHost
import platform.Foundation.NSURLErrorDomain
import platform.Foundation.NSURLErrorSecureConnectionFailed
import platform.Foundation.NSURLErrorTimedOut
import platform.Foundation.NSURLRequest
import platform.UIKit.UIAlertAction
import platform.UIKit.UIAlertActionStyleCancel
import platform.UIKit.UIAlertActionStyleDefault
import platform.UIKit.UIAlertController
import platform.UIKit.UIAlertControllerStyleAlert
import platform.UIKit.UIColor
import platform.UIKit.UIGestureRecognizer
import platform.UIKit.UIGestureRecognizerDelegateProtocol
import platform.UIKit.UIGestureRecognizerStateBegan
import platform.UIKit.UIGestureRecognizerStateChanged
import platform.UIKit.UIGestureRecognizerStateEnded
import platform.UIKit.UIPanGestureRecognizer
import platform.UIKit.UIScreen
import platform.UIKit.UIScrollViewContentInsetAdjustmentBehavior
import platform.UIKit.UITextField
import platform.WebKit.WKBackForwardListItem
import platform.WebKit.WKDownload
import platform.WebKit.WKFrameInfo
import platform.WebKit.WKNavigation
import platform.WebKit.WKNavigationAction
import platform.WebKit.WKNavigationActionPolicy
import platform.WebKit.WKNavigationDelegateProtocol
import platform.WebKit.WKNavigationResponse
import platform.WebKit.WKNavigationResponsePolicy
import platform.WebKit.WKScriptMessage
import platform.WebKit.WKScriptMessageHandlerProtocol
import platform.WebKit.WKUIDelegateProtocol
import platform.WebKit.WKUserContentController
import platform.WebKit.WKUserScript
import platform.WebKit.WKUserScriptInjectionTime
import platform.WebKit.WKWebView
import platform.WebKit.WKWebViewConfiguration
import platform.WebKit.WKWindowFeatures
import platform.darwin.DISPATCH_TIME_NOW
import platform.darwin.NSEC_PER_MSEC
import platform.darwin.NSObject
import platform.darwin.dispatch_after
import platform.darwin.dispatch_get_main_queue
import platform.darwin.dispatch_time
import vitapmate.core.WebSession
import vitapmate.host.IosCookiePort
import vitapmate.observability.Log
import vitapmate.platform.Platform
import vitapmate.platform.nanoTime
import vitapmate.platform.topViewController
import vitapmate.ui.ToastTone
import vitapmate.ui.showToast

private const val BRIDGE_NAME = "vitapmate"

/** `window.vitapmate.call`, which [VtopScripts.BRIDGE] expects, over WebKit's message handler. */
private const val HANDLER = """
window.vitapmate = {
  call: function(name, json) { window.webkit.messageHandlers.vitapmate.postMessage([name, JSON.parse(json)]); }
};
"""

/** There is one window, as on Android. A form is turned here, since a new window's request comes to the app without its body. */
private const val SAME_WINDOW = """
(function() {
  function own(form) { if (form.getAttribute('target') === '_blank') form.removeAttribute('target'); }
  document.addEventListener('submit', function(e) { own(e.target); }, true);
  const submit = HTMLFormElement.prototype.submit;
  HTMLFormElement.prototype.submit = function() { own(this); return submit.call(this); };
})();
"""

private const val DESKTOP_USER_AGENT =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15"

private val SAFE_SCHEMES = setOf("https", "http", "mailto", "tel")

/** Owns the VTOP `WKWebView` and its in-page navigation history. Main thread only. */
@Stable
internal class VtopIosBrowser(
    private val onLoginPage: () -> Unit,
    private val onAuthenticated: () -> Unit,
    private val onLost: (flow: String) -> Unit,
) : VtopBrowserController {
    /** Compared with `==`: WebKit hands back the same view in another Kotlin wrapper. */
    var view: WKWebView? = null
        private set
    override var progress by mutableIntStateOf(0)
        private set
    override var pageLoading by mutableStateOf(true)
        private set
    private var requests by mutableIntStateOf(0)
    override var hasContent by mutableStateOf(false)
        private set
    override var error by mutableStateOf<String?>(null)
        private set
    override var page by mutableStateOf<VtopPage?>(null)
        private set
    override var canStepBack by mutableStateOf(false)
        private set
    override var reloading by mutableStateOf(false)
        private set
    override var dark = false
    override var compact = true
    override var desktop = false
    override var flow: String? = null
    override var onPull: (Float) -> Unit = {}
    override var onPullEnd: (Float) -> Unit = {}
    override var onVisit: (VtopPage) -> Unit = {}
    override val busy get() = pageLoading || requests > 0

    // The web view holds it weakly.
    private val delegate = Delegate()
    private val history = mutableListOf<VtopPage>()
    private var sidebar: List<VtopPage>? = null
    private var innerAtTop = true
    private var restoring: String? = null
    private var menuRequest: String? = null
    private var menuSequence = 0
    private var startUrl: String? = null
    private var pageStart = 0L
    private var reopen: VtopPage? = null
    private var navigation: WKNavigation? = null
    private var trackingProgress = false

    /** The one web view, made on first use: a host recreated around it gets the same view and page back. */
    fun create(background: UIColor): WKWebView = view?.also { it.removeFromSuperview() } ?: make(background)

    private fun make(background: UIColor): WKWebView {
        val configuration = WKWebViewConfiguration().apply {
            userContentController.addScriptMessageHandler(delegate, BRIDGE_NAME)
            // Pinch zoom for VTOP's tables, whatever its viewport tag says.
            ignoresViewportScaleLimits = true
        }
        return WKWebView(CGRectMake(0.0, 0.0, 0.0, 0.0), configuration).apply {
            opaque = false
            backgroundColor = background
            scrollView.backgroundColor = background
            // The screen already keeps clear of the bars, and has its own pull to refresh.
            scrollView.contentInsetAdjustmentBehavior = UIScrollViewContentInsetAdjustmentBehavior.UIScrollViewContentInsetAdjustmentNever
            scrollView.bounces = false
            navigationDelegate = delegate
            UIDelegate = delegate
            addGestureRecognizer(UIPanGestureRecognizer(delegate, NSSelectorFromString("pulled:")).also { it.delegate = delegate })
            // Safari's Web Inspector, in debug builds only (iOS 16.4 and newer).
            if (kotlin.native.Platform.isDebugBinary && respondsToSelector(NSSelectorFromString("setInspectable:"))) inspectable = true
            view = this
            applyPreferences()
        }
    }

    override fun destroy() {
        startUrl?.let(IosCookiePort::syncFromWebView)
        view?.apply {
            stopLoading()
            navigationDelegate = null
            UIDelegate = null
            // It holds its handler strongly.
            configuration.userContentController.removeScriptMessageHandlerForName(BRIDGE_NAME)
        }
        view = null
        navigation = null
        hasContent = false
        pageLoading = true
        requests = 0
        progress = 0
        reloading = false
        error = null
        menuRequest = null
        sidebar = null
        canStepBack = false
    }

    override fun open(session: WebSession) {
        val web = view
        startUrl = session.startUrl
        IosCookiePort.syncToWebView {
            if (web == null || view != web) return@syncToWebView
            // Signed in again: back to the page shown, not Home.
            reopen = page
            home(reload = true)
        }
    }

    override fun home(reload: Boolean) {
        val web = view ?: return
        val start = startUrl ?: return
        error = null
        if (!reload) {
            web.ask(VtopScripts.HOME) { opened -> if (opened) visited("", "") else home(reload = true) }
            return
        }
        page = null
        startOver()
        web.load(start)
    }

    /**
     * Loads the document again. VTOP shows its pages in place, so that is Home: the page shown
     * opens again once it is back, and the title stays meanwhile.
     */
    override fun reload() {
        val web = view ?: return
        error = null
        reloading = true
        reopen = page
        startOver()
        // With no page yet (the first load failed), reload() does nothing.
        if (web.URL != null) web.reload() else startUrl?.let { web.load(it) }
    }

    private fun startOver() {
        history.clear()
        history += VtopPage("", "")
        sidebar = null
        stepBack()
    }

    private fun WKWebView.load(url: String) {
        NSURL.URLWithString(url)?.let { loadRequest(NSURLRequest(it)) }
    }

    /** Applies them to this page, and to the next ones before they first draw. */
    override fun applyPreferences() {
        val web = view ?: return
        val preferences = VtopScripts.preferences(dark, compact, desktop)
        web.customUserAgent = DESKTOP_USER_AGENT.takeIf { desktop }
        web.configuration.userContentController.apply {
            removeAllUserScripts()
            listOf(HANDLER, SAME_WINDOW, VtopScripts.BRIDGE, VtopScripts.ACTIVITY, VtopScripts.SCROLL, preferences).forEach {
                addUserScript(WKUserScript(it, WKUserScriptInjectionTime.WKUserScriptInjectionTimeAtDocumentStart, forMainFrameOnly = true))
            }
        }
        web.evaluateJavaScript(preferences, null)
    }

    private fun stepBack() {
        canStepBack = history.size >= 2 || previousDocument() != null
    }

    /**
     * The web view's previous document, when it is another VTOP page. Earlier loads of the same
     * page (the start page loaded again, a reload) and the login page don't count: Home is the root.
     */
    private fun previousDocument(): WKBackForwardListItem? {
        val list = view?.backForwardList ?: return null
        val current = list.currentItem?.URL?.path
        return list.backList.filterIsInstance<WKBackForwardListItem>().lastOrNull { it.URL.path != current }
            ?.takeIf { isVtop(it.URL) && !isLogin(it.URL) }
    }

    override fun pages(done: (List<VtopPage>) -> Unit) {
        sidebar?.takeIf { it.isNotEmpty() }?.let { return done(it) }
        val web = view ?: return done(emptyList())
        web.evaluateJavaScript(VtopScripts.PAGES) { result, _ ->
            val pages = (result as? List<*>).orEmpty().mapNotNull { item ->
                val link = item as? Map<*, *> ?: return@mapNotNull null
                VtopPage(link.text("url"), link.text("title"), link.text("section")).takeIf { it.url.isNotEmpty() && it.title.isNotEmpty() }
            }
            if (pages.isNotEmpty()) sidebar = pages
            done(pages)
        }
    }

    /** Opens sidebar page [url], showing a notice if VTOP no longer exposes it. */
    override fun openMenu(url: String) {
        val web = view ?: return
        val request = "${++menuSequence}"
        menuRequest = request
        web.evaluateJavaScript(VtopScripts.waitForMenu(url, request), null)
        later(11_000) { if (view == web && menuRequest == request) menuFailed() }
    }

    private fun menuFailed() {
        menuRequest = null
        error = "Couldn't open that VTOP page. Try going back to Home."
    }

    /**
     * Back inside VTOP: closes an overlay, else reopens the previous sidebar page, else the web
     * view's own history. [done] gets false when there was nothing to go back to.
     */
    override fun back(done: (Boolean) -> Unit) {
        val web = view ?: return done(false)
        var answered = false
        web.ask(VtopScripts.CLOSE_OVERLAY) { closed ->
            if (answered) return@ask
            answered = true
            done(closed || previousPage(web))
        }
        // The arrow is the only way out of the screen, so a stuck page mustn't hold it.
        later(2_000) {
            if (answered) return@later
            answered = true
            done(false)
        }
    }

    private fun previousPage(web: WKWebView): Boolean {
        if (history.size < 2) {
            web.goToBackForwardListItem(previousDocument() ?: return false)
            return true
        }
        history.removeAt(history.lastIndex)
        val target = history.last()
        page = target.takeIf { it.url.isNotEmpty() }
        if (target.url.isEmpty()) {
            home()
        } else {
            restoring = target.url
            openMenu(target.url)
        }
        stepBack()
        return true
    }

    private fun visited(url: String, title: String) {
        if (url.contains("/download", ignoreCase = true)) return
        val restored = restoring
        restoring = null
        if (restored != null && restored == url) return
        val visit = VtopPage(url, title.ifEmpty { "VTOP" }, sidebar?.firstOrNull { it.url == url }?.section.orEmpty())
        when {
            // Home is the root; nothing before it is worth returning to.
            url.isEmpty() -> history.clear().also { history += visit }
            history.lastOrNull()?.url == url -> history[history.lastIndex] = visit
            else -> {
                history += visit
                if (history.size > 30) history.removeAt(0)
            }
        }
        page = visit.takeIf { url.isNotEmpty() }
        stepBack()
        innerAtTop = true
        if (url.isNotEmpty()) onVisit(visit)
        Log.info(VTOP_LOG_SRC, "page", flow, mapOf("menu" to vtopUrlPath(url), "depth" to history.size.toString()))
    }

    private fun handle(name: String, args: List<*>) {
        when (name) {
            "vtopScroll" -> innerAtTop = args.getOrNull(0).isTrue()
            "vtopMenuChanged" -> visited(args.getOrNull(0) as? String ?: "", args.getOrNull(1) as? String ?: "")
            "vtopMenuResult" -> if (args.getOrNull(0) == menuRequest) {
                if (args.getOrNull(1).isTrue()) menuRequest = null else menuFailed()
            }
            "vtopActivity" -> activity(args.getOrNull(0) as? Map<*, *> ?: return)
        }
    }

    private fun activity(event: Map<*, *>) {
        when (event["type"]) {
            "activity" -> requests = event.number("active").toInt()
            "ready" -> whenSignedIn(onAuthenticated)
            // A request inside the page landed on the login page: the session ran out while browsing.
            "login" -> {
                Log.info(VTOP_LOG_SRC, "login page in request", flow)
                onLoginPage()
            }
            // Aggregate numbers only, never URLs, resource names or response bodies.
            "timing" -> Log.info(VTOP_LOG_SRC, "resource timing", flow, listOf("duration", "resources", "transferBytes", "zeroTransfer").associateWith { event.number(it).toString() })
        }
    }

    private fun whenSignedIn(then: () -> Unit) {
        val web = view ?: return
        web.ask(VtopScripts.AUTHENTICATED) { signedIn -> if (signedIn && view == web) then() }
    }

    /** Kotlin can't observe `estimatedProgress` (KVO needs an Objective-C override), so it is read while a page loads. */
    private fun trackProgress(web: WKWebView) {
        trackingProgress = view == web && pageLoading
        if (!trackingProgress) return
        progress = (web.estimatedProgress * 100).toInt()
        later(100) { trackProgress(web) }
    }

    private fun loadEnded() {
        pageLoading = false
        reloading = false
    }

    private fun started(web: WKWebView, started: WKNavigation?) {
        navigation = started
        pageStart = nanoTime()
        pageLoading = true
        requests = 0
        progress = 0
        error = null
        innerAtTop = true
        if (!trackingProgress) trackProgress(web)
    }

    private fun finished(web: WKWebView) {
        loadEnded()
        hasContent = true
        stepBack()
        val url = web.URL?.takeIf(::isVtop) ?: return
        IosCookiePort.syncFromWebView(url.absoluteString.orEmpty())
        val path = url.path.orEmpty()
        if (isLogin(url)) {
            Log.info(VTOP_LOG_SRC, "login page", flow, mapOf("path" to path))
            return onLoginPage()
        }
        Log.info(VTOP_LOG_SRC, "page loaded", flow, mapOf("path" to path, "ms" to ((nanoTime() - pageStart) / 1_000_000).toString()))
        // The header's height is known only now.
        web.evaluateJavaScript(VtopScripts.preferences(dark, compact, desktop), null)
        whenSignedIn {
            onAuthenticated()
            reopen?.takeIf { it.url.isNotEmpty() }?.let {
                Log.info(VTOP_LOG_SRC, "reopen page", flow, mapOf("menu" to vtopUrlPath(it.url)))
                openMenu(it.url)
            }
            reopen = null
        }
    }

    private fun failed(failed: WKNavigation?, why: NSError) {
        // Another load took its place.
        if (failed != null && failed != navigation) return
        loadEnded()
        // Stopped by the app or turned into a download: the page before it is still there.
        if (why.domain == "WebKitErrorDomain" || (why.domain == NSURLErrorDomain && why.code == NSURLErrorCancelled)) return
        Log.warn(VTOP_LOG_SRC, "load failed", flow, mapOf("domain" to why.domain.orEmpty(), "code" to why.code.toString()))
        val timedOut = why.domain == NSURLErrorDomain && why.code == NSURLErrorTimedOut
        val hostFailed = why.domain == NSURLErrorDomain && why.code in VTOP_HOST_ERRORS
        error = vtopLoadErrorMessage(timedOut = timedOut, online = hostFailed)
    }

    /** True when the web view may load [action] itself; a link out of VTOP opens in the browser. */
    private fun allows(action: WKNavigationAction): Boolean {
        val url = action.request.URL ?: return false
        val scheme = url.scheme?.lowercase()
        // No target frame: a new window.
        val main = action.targetFrame?.mainFrame ?: true
        val fields = mapOf("main" to main.toString())
        return when {
            isVtop(url) || scheme == "about" || scheme == "blob" -> true
            scheme !in SAFE_SCHEMES -> {
                Log.warn(VTOP_LOG_SRC, "blocked scheme", flow, fields + ("scheme" to scheme.orEmpty()))
                false
            }
            // As on Android, where only a frame's other schemes are blocked (VTOP's login shows a CAPTCHA in one).
            !main -> scheme == "https" || scheme == "http"
            else -> {
                Log.info(VTOP_LOG_SRC, "left VTOP", flow, fields + ("host" to url.host.orEmpty()))
                if (!Platform.actions.openUrl(url.absoluteString.orEmpty())) showToast("Can't open link", "No app on this phone opens it.", tone = ToastTone.Error)
                false
            }
        }
    }

    /** Attachments, and what Android's web view can't show either: PDFs go to Docs, not over VTOP. */
    private fun downloads(answer: WKNavigationResponse): Boolean {
        val http = answer.response as? NSHTTPURLResponse
        val attached = http?.valueForHTTPHeaderField("Content-Disposition")?.trim()?.startsWith("attachment", ignoreCase = true) == true
        return attached || !answer.canShowMIMEType || answer.response.MIMEType == "application/pdf"
    }

    private fun checkStatus(answer: WKNavigationResponse) {
        val status = (answer.response as? NSHTTPURLResponse)?.statusCode ?: return
        if (status < 400) return
        Log.warn(VTOP_LOG_SRC, "http error", flow, mapOf("path" to answer.response.URL?.path.orEmpty(), "status" to status.toString(), "main" to answer.forMainFrame.toString()))
        if (answer.forMainFrame) error = vtopHttpErrorMessage(status.toInt())
    }

    private fun download(download: WKDownload) {
        // Save to Docs under "outing" for outing pages, otherwise "vtop".
        val outing = listOfNotNull(page?.url, download.originalRequest?.URL?.absoluteString, view?.URL?.absoluteString)
            .any { it.lowercase().let { u -> "studentweekendouting" in u || "studentgeneralouting" in u } }
        VtopDownload.start(download, if (outing) "outing" else "vtop", flow)
    }

    private fun pulling(pan: UIPanGestureRecognizer, web: WKWebView): Boolean {
        val down = pan.velocityInView(web).useContents { y > abs(x) }
        return down && web.scrollView.contentOffset.useContents { y <= 0.0 } && innerAtTop && !reloading
    }

    private inner class Delegate :
        NSObject(),
        WKNavigationDelegateProtocol,
        WKUIDelegateProtocol,
        WKScriptMessageHandlerProtocol,
        UIGestureRecognizerDelegateProtocol {
        private var pulling = false

        override fun userContentController(userContentController: WKUserContentController, didReceiveScriptMessage: WKScriptMessage) {
            val frame = didReceiveScriptMessage.frameInfo
            if (didReceiveScriptMessage.webView != view || !frame.mainFrame || frame.securityOrigin.run { "$protocol://$host" } != VtopScripts.ORIGIN) return
            val (name, args) = (didReceiveScriptMessage.body as? List<*>)?.takeIf { it.size == 2 } ?: return
            handle(name as? String ?: return, args as? List<*> ?: return)
        }

        override fun webView(webView: WKWebView, decidePolicyForNavigationAction: WKNavigationAction, decisionHandler: (WKNavigationActionPolicy) -> Unit) = decisionHandler(
            when {
                !allows(decidePolicyForNavigationAction) -> WKNavigationActionPolicy.WKNavigationActionPolicyCancel
                decidePolicyForNavigationAction.shouldPerformDownload -> WKNavigationActionPolicy.WKNavigationActionPolicyDownload
                else -> WKNavigationActionPolicy.WKNavigationActionPolicyAllow
            },
        )

        override fun webView(webView: WKWebView, decidePolicyForNavigationResponse: WKNavigationResponse, decisionHandler: (WKNavigationResponsePolicy) -> Unit) {
            checkStatus(decidePolicyForNavigationResponse)
            decisionHandler(if (downloads(decidePolicyForNavigationResponse)) WKNavigationResponsePolicy.WKNavigationResponsePolicyDownload else WKNavigationResponsePolicy.WKNavigationResponsePolicyAllow)
        }

        override fun webView(webView: WKWebView, navigationAction: WKNavigationAction, didBecomeDownload: WKDownload) = download(didBecomeDownload)

        override fun webView(webView: WKWebView, navigationResponse: WKNavigationResponse, didBecomeDownload: WKDownload) = download(didBecomeDownload)

        @ObjCSignatureOverride
        override fun webView(webView: WKWebView, didStartProvisionalNavigation: WKNavigation?) = started(webView, didStartProvisionalNavigation)

        @ObjCSignatureOverride
        override fun webView(webView: WKWebView, didCommitNavigation: WKNavigation?) {
            hasContent = true
            stepBack()
        }

        @ObjCSignatureOverride
        override fun webView(webView: WKWebView, didFinishNavigation: WKNavigation?) = finished(webView)

        @ObjCSignatureOverride
        override fun webView(webView: WKWebView, didFailProvisionalNavigation: WKNavigation?, withError: NSError) = failed(didFailProvisionalNavigation, withError)

        @ObjCSignatureOverride
        override fun webView(webView: WKWebView, didFailNavigation: WKNavigation?, withError: NSError) = failed(didFailNavigation, withError)

        override fun webViewWebContentProcessDidTerminate(webView: WKWebView) {
            Log.warn(VTOP_LOG_SRC, "render process gone", flow)
            onLost(flow.orEmpty())
        }

        override fun webView(webView: WKWebView, createWebViewWithConfiguration: WKWebViewConfiguration, forNavigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures): WKWebView? {
            webView.loadRequest(forNavigationAction.request)
            return null
        }

        override fun webView(webView: WKWebView, runJavaScriptAlertPanelWithMessage: String, initiatedByFrame: WKFrameInfo, completionHandler: () -> Unit) =
            ask(runJavaScriptAlertPanelWithMessage, cancel = false) { completionHandler() }

        override fun webView(webView: WKWebView, runJavaScriptConfirmPanelWithMessage: String, initiatedByFrame: WKFrameInfo, completionHandler: (Boolean) -> Unit) =
            ask(runJavaScriptConfirmPanelWithMessage) { completionHandler(it != null) }

        override fun webView(webView: WKWebView, runJavaScriptTextInputPanelWithPrompt: String, defaultText: String?, initiatedByFrame: WKFrameInfo, completionHandler: (String?) -> Unit) =
            ask(runJavaScriptTextInputPanelWithPrompt, input = defaultText.orEmpty(), answer = completionHandler)

        // Taps and scrolls still reach the page.
        override fun gestureRecognizer(gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWithGestureRecognizer: UIGestureRecognizer): Boolean = true

        /**
         * Only a downward drag that starts at the very top pulls. A second finger (pinch zoom) or a
         * sideways drag (a wide table) is the page's.
         */
        @ObjCAction
        fun pulled(pan: UIPanGestureRecognizer) {
            val web = view ?: return
            if (pan.state == UIGestureRecognizerStateBegan) pulling = pulling(pan, web)
            if (!pulling) return
            val distance = (pan.translationInView(web).useContents { y } * UIScreen.mainScreen.scale).toFloat().coerceAtLeast(0f)
            val moving = pan.state == UIGestureRecognizerStateBegan || pan.state == UIGestureRecognizerStateChanged
            if (moving && pan.numberOfTouches <= 1uL) return onPull(distance)
            pulling = false
            onPullEnd(if (pan.state == UIGestureRecognizerStateEnded) distance else 0f)
        }
    }
}

/** A page's alert, confirm or prompt ([input]); [answer] gets null when cancelled, and is always called (WebKit stops the app otherwise). */
private fun ask(message: String, cancel: Boolean = true, input: String? = null, answer: (String?) -> Unit) {
    val alert = UIAlertController.alertControllerWithTitle(null, message, UIAlertControllerStyleAlert)
    input?.let { text -> alert.addTextFieldWithConfigurationHandler { it?.text = text } }
    if (cancel) alert.addAction(UIAlertAction.actionWithTitle("Cancel", UIAlertActionStyleCancel) { answer(null) })
    alert.addAction(UIAlertAction.actionWithTitle("OK", UIAlertActionStyleDefault) { answer((alert.textFields?.firstOrNull() as? UITextField)?.text.orEmpty()) })
    topViewController()?.presentViewController(alert, animated = true, completion = null)
    if (alert.presentingViewController == null) answer(null)
}

private fun WKWebView.ask(script: String, done: (Boolean) -> Unit) = evaluateJavaScript(script) { result, _ -> done(result.isTrue()) }

private fun later(ms: Long, block: () -> Unit) = dispatch_after(dispatch_time(DISPATCH_TIME_NOW, ms * NSEC_PER_MSEC.toLong()), dispatch_get_main_queue(), block)

private fun isVtop(url: NSURL) = "${url.scheme}://${url.host}" == VtopScripts.ORIGIN

private fun isLogin(url: NSURL) = url.path.orEmpty().startsWith("/vtop/login")

private fun Any?.isTrue(): Boolean = (this as? NSNumber)?.boolValue == true

private fun Map<*, *>.text(key: String): String = this[key] as? String ?: ""

private val VTOP_HOST_ERRORS = setOf(
    NSURLErrorCannotConnectToHost,
    NSURLErrorSecureConnectionFailed,
    NSURLErrorBadServerResponse,
)

private fun Map<*, *>.number(key: String): Long = (this[key] as? NSNumber)?.longLongValue ?: 0L
