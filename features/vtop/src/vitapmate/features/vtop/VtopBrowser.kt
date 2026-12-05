package vitapmate.features.vtop

import android.annotation.SuppressLint
import android.app.DownloadManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.graphics.Bitmap
import android.net.Uri
import android.os.SystemClock
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.RenderProcessGoneDetail
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.runtime.*
import kotlin.math.abs
import org.json.JSONArray
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.WebSession
import vitapmate.data.AppScope
import vitapmate.data.Docs
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.ui.ToastTone
import vitapmate.ui.showToast

/** A page in VTOP's sidebar, under its sidebar [section]; [url] "" is VTOP's Home. */
internal data class VtopPage(val url: String, val title: String, val section: String = "")

/**
 * The web view and what the screen draws from it: progress, the page shown, the in-VTOP back
 * history (VTOP loads its pages in place, so the web view's own history stays short). Port of
 * the Flutter app's `vtop_webview_body.dart`.
 */
@Stable
internal class VtopBrowser(
    /** VTOP sent the view to its login page: the session is gone. */
    private val onLoginPage: () -> Unit,
    /** A signed-in page (with its sidebar) is showing. */
    private val onAuthenticated: () -> Unit,
    /** The page's process died; this view can't be used any more. */
    private val onLost: () -> Unit,
    /** A page asked for a file (`<input type=file>`). */
    private val onChooseFile: (ValueCallback<Array<Uri>>, WebChromeClient.FileChooserParams) -> Boolean,
) {
    var view: WebView? = null
        private set
    var progress by mutableIntStateOf(0)
        private set
    var pageLoading by mutableStateOf(true)
        private set
    /** Requests VTOP's page has open (its in-place navigation). */
    var requests by mutableIntStateOf(0)
        private set
    var hasContent by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    /** The page shown, null for Home. */
    var page by mutableStateOf<VtopPage?>(null)
        private set
    /** Back has somewhere to go inside VTOP (a previous page); drives the back callback. */
    var canStepBack by mutableStateOf(false)
        private set
    var dark = false
    var compact = true
    var desktop = false
    /** The flow that opened the view, on its log lines. */
    var flow: String? = null
    /** A reload runs (pull-to-refresh shows until the page finishes). */
    var reloading by mutableStateOf(false)
        private set
    /** Pull-to-refresh: how far the finger pulled down from the top (px); then where it let go. */
    var onPull: (Float) -> Unit = {}
    var onPullEnd: (Float) -> Unit = {}
    /** Nothing inside the page is scrolled down ([VtopScripts.SCROLL]). */
    private var innerAtTop = true
    /** A sidebar page was opened (for the recent pages). */
    var onVisit: (VtopPage) -> Unit = {}
    /** The sidebar's pages, read once per loaded document. */
    private var sidebar: List<VtopPage>? = null

    private val history = mutableListOf<VtopPage>()
    private var restoring: String? = null
    private var menuRequest: String? = null
    private var menuSequence = 0
    private var startUrl: String? = null
    private var pageStart = 0L
    /** The page to open again once the next document is signed in (after a reload or a sign-in again). */
    private var reopen: VtopPage? = null
    private var assets: VtopAssets? = null
    private var userAgent = ""

    val busy get() = pageLoading || requests > 0

    /**
     * The one web view, made on first use. A host recreated around it (nav transitions move the
     * screen) gets the same view and page back.
     */
    fun create(context: Context, background: Int): WebView =
        view?.also { (it.parent as? ViewGroup)?.removeView(it) } ?: make(context, background)

    @SuppressLint("SetJavaScriptEnabled", "ClickableViewAccessibility")
    private fun make(context: Context, background: Int): WebView = WebView(context).apply {
        // As the Flutter app (isInspectable: kDebugMode): chrome://inspect in debug builds only.
        WebView.setWebContentsDebuggingEnabled(context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0)
        // AndroidView's default WRAP_CONTENT puts the WebView in its wrap-content height mode, where
        // CSS `100vh` is 0: VTOP's whole page (`#page_outline.vh-100`) collapses to nothing.
        layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        setBackgroundColor(background)
        settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            cacheMode = WebSettings.LOAD_DEFAULT
            // VTOP's viewport tag decides the width (desktop mode rewrites it); pinch zoom for its tables.
            useWideViewPort = true
            loadWithOverviewMode = true
            builtInZoomControls = true
            displayZoomControls = false
            setSupportMultipleWindows(false)
        }
        userAgent = settings.userAgentString
        assets = VtopAssets(context.cacheDir)
        addJavascriptInterface(Bridge(this), "vitapmate")
        webViewClient = Client()
        webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(view: WebView, newProgress: Int) {
                if (this@VtopBrowser.view !== view) return
                this@VtopBrowser.progress = newProgress
            }

            override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams) =
                onChooseFile(callback, params)
        }
        var startX = 0f
        var startY = 0f
        var pulling = false
        val slop = ViewConfiguration.get(context).scaledTouchSlop
        fun stopPull() {
            if (pulling) onPullEnd(0f)
            pulling = false
        }
        // Taps and scrolls still reach the page; only a downward drag that starts at the very top
        // pulls. A second finger (pinch zoom) or a sideways drag (a wide table) is the page's.
        setOnTouchListener { _, event ->
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    startX = event.x
                    startY = event.y
                    pulling = !canScrollVertically(-1) && innerAtTop && !reloading
                }
                MotionEvent.ACTION_POINTER_DOWN -> stopPull()
                MotionEvent.ACTION_MOVE -> if (pulling) {
                    val dx = abs(event.x - startX)
                    val dy = event.y - startY
                    if (dx > slop && dx > dy) stopPull() else onPull((dy - slop).coerceAtLeast(0f))
                }
                MotionEvent.ACTION_UP -> if (pulling) onPullEnd(event.y - startY - slop).also { pulling = false }
                MotionEvent.ACTION_CANCEL -> stopPull()
            }
            false
        }
        setDownloadListener { url, userAgent, disposition, mime, _ -> download(context, url, userAgent, disposition, mime) }
        view = this
    }

    /** When the screen leaves, or the page's process died (a new view is made next). */
    fun destroy() {
        view?.destroy()
        view = null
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

    /** Loads [session]'s start page from scratch (after fresh cookies were set). */
    fun open(session: WebSession) {
        startUrl = session.startUrl
        // Signed in again: back to the page shown, not Home.
        reopen = page
        home(reload = true)
    }

    /** VTOP's Home: in place when the page has it, else loaded again. */
    fun home(reload: Boolean = false) {
        val view = view ?: return
        val start = startUrl ?: return
        error = null
        if (!reload) {
            view.evaluateJavascript(VtopScripts.HOME) { opened ->
                if (opened == "true") visited("", "") else home(reload = true)
            }
            return
        }
        history.clear()
        history += VtopPage("", "")
        page = null
        sidebar = null
        stepBack()
        view.loadUrl(start)
    }

    /**
     * Loads the document again. VTOP shows its pages in place, so that is Home: the page shown
     * opens again once it is back, and the title stays meanwhile.
     */
    fun reload() {
        val view = view ?: return
        error = null
        reloading = true
        reopen = page
        history.clear()
        history += VtopPage("", "")
        sidebar = null
        stepBack()
        view.reload()
    }

    /** Applies the view preferences to the page shown now (new pages get them on load). */
    fun applyPreferences() {
        view?.evaluateJavascript(VtopScripts.preferences(dark, compact, desktop), null)
    }

    /** Flutter's document-start scripts: the bridge shim, activity, preferences (each runs once per document). */
    private fun inject(view: WebView) {
        view.evaluateJavascript(VtopScripts.BRIDGE, null)
        view.evaluateJavascript(VtopScripts.ACTIVITY, null)
        view.evaluateJavascript(VtopScripts.SCROLL, null)
        applyPreferences()
    }

    private fun stepBack() {
        canStepBack = history.size >= 2 || previousDocument() != null
    }

    /**
     * Steps (negative) back to the web view's previous document, when it is another VTOP page. Earlier loads of the same
     * page (the start page loaded again, a reload) and the login page don't count: Home is the root.
     */
    private fun previousDocument(): Int? {
        val list = view?.copyBackForwardList() ?: return null
        val current = list.currentItem?.url?.let { Uri.parse(it).path }
        val index = (list.currentIndex - 1 downTo 0).firstOrNull { Uri.parse(list.getItemAtIndex(it).url).path != current } ?: return null
        val uri = Uri.parse(list.getItemAtIndex(index).url)
        return (index - list.currentIndex).takeIf { isVtop(uri) && !uri.path.orEmpty().startsWith("/vtop/login") }
    }

    /** Every page in VTOP's sidebar ([VtopScripts.PAGES]); empty until a signed-in page is open. */
    fun pages(done: (List<VtopPage>) -> Unit) {
        sidebar?.takeIf { it.isNotEmpty() }?.let { return done(it) }
        val view = view ?: return done(emptyList())
        view.evaluateJavascript(VtopScripts.PAGES) { json ->
            val list = runCatching { JSONArray(json) }.getOrNull()
            val pages = (0 until (list?.length() ?: 0)).mapNotNull { i ->
                val o = list?.optJSONObject(i) ?: return@mapNotNull null
                VtopPage(o.optString("url"), o.optString("title"), o.optString("section")).takeIf { it.url.isNotEmpty() && it.title.isNotEmpty() }
            }
            if (pages.isNotEmpty()) sidebar = pages
            done(pages)
        }
    }

    /** Opens the sidebar page [url] (Flutter's `openMenu`); a notice when VTOP no longer has it. */
    fun openMenu(url: String) {
        val view = view ?: return
        val request = "${++menuSequence}"
        menuRequest = request
        view.evaluateJavascript(VtopScripts.waitForMenu(url, request), null)
        view.postDelayed({ if (this.view === view && menuRequest == request) menuFailed() }, 11_000)
    }

    private fun menuFailed() {
        menuRequest = null
        error = "Couldn't open that VTOP page. Try going back to Home."
    }

    /**
     * Back inside VTOP: closes an overlay, else reopens the previous sidebar page, else the web
     * view's own history. [done] gets false when there was nothing to go back to.
     */
    fun back(done: (Boolean) -> Unit) {
        val view = view ?: return done(false)
        view.evaluateJavascript(VtopScripts.CLOSE_OVERLAY) { closed ->
            if (closed == "true") return@evaluateJavascript done(true)
            if (history.size >= 2) {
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
                return@evaluateJavascript done(true)
            }
            val steps = previousDocument()
            if (steps != null) {
                view.goBackOrForward(steps)
                done(true)
            } else {
                done(false)
            }
        }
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
        Log.info(SRC, "page", flow, mapOf("menu" to pathOf(url), "depth" to history.size.toString()))
    }

    private fun download(context: Context, url: String, userAgent: String?, disposition: String?, mime: String?) {
        val name = URLUtil.guessFileName(url, disposition, mime)
        // The web view only on its own thread; DownloadManager's insert off it.
        val referer = view?.url.orEmpty()
        val outing = listOfNotNull(page?.url, url, view?.url).any { it.lowercase().let { u -> "studentweekendouting" in u || "studentgeneralouting" in u } }
        AppScope.launch { attempt { withContext(Dispatchers.IO) {
            val request = DownloadManager.Request(Uri.parse(url))
                .addRequestHeader("Cookie", CookieManager.getInstance().getCookie(url).orEmpty())
                .addRequestHeader("User-Agent", userAgent.orEmpty())
                .addRequestHeader("Referer", referer)
                .setMimeType(mime)
                .setTitle(name)
                // Progress only: the finished file moves on, so a "completed" tap would find nothing.
                // In DownloadManager's own cache (a stopped download leaves nothing in the app's
                // storage); Docs.watchDownload moves it to the download folder.
                .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE)
            val id = context.getSystemService(DownloadManager::class.java).enqueue(request)
            // Into Docs and the download folder; outing pages' files as "outing" (the Flutter app's `_isOutingDownload`).
            Docs.watchDownload(context, id, name, if (outing) "outing" else "vtop")
        } }.fold(
            {
                Log.info(SRC, "download started", flow, mapOf("path" to pathOf(url), "mime" to mime.orEmpty()))
                showToast("Downloading", "$name is saving to your download folder.")
            },
            { e ->
                Log.warn(SRC, "download failed: ${e::class.simpleName}", flow, mapOf("path" to pathOf(url)))
                showToast("Download failed", "Please try the download again.", tone = ToastTone.Error)
            },
        ) }
    }

    /** flutter_inappwebview's `callHandler` from the scripts ([VtopScripts.BRIDGE]), on the bridge thread. */
    private inner class Bridge(private val owner: WebView) {
        @JavascriptInterface
        fun call(name: String, json: String) {
            val args = runCatching { JSONArray(json) }.getOrNull() ?: return
            owner.post { if (this@VtopBrowser.view === owner) handle(name, args) }
        }
    }

    private fun handle(name: String, args: JSONArray) {
        when (name) {
            "vtopScroll" -> innerAtTop = args.optBoolean(0, true)
            "vtopMenuChanged" -> visited(args.optString(0), args.optString(1))
            "vtopMenuResult" -> if (args.optString(0) == menuRequest) {
                if (args.optBoolean(1)) menuRequest = null else menuFailed()
            }
            "vtopActivity" -> {
                val event = args.optJSONObject(0) ?: return
                when (event.optString("type")) {
                    "activity" -> requests = event.optInt("active")
                    "ready" -> view?.let { active ->
                        active.evaluateJavascript(VtopScripts.AUTHENTICATED) {
                            if (it == "true" && this@VtopBrowser.view === active) onAuthenticated()
                        }
                    }
                    // A request inside the page landed on the login page: the session ran out while browsing.
                    "login" -> {
                        Log.info(SRC, "login page in request", flow)
                        onLoginPage()
                    }
                    // Aggregate numbers only, never URLs, resource names or response bodies.
                    "timing" -> Log.info(SRC, "resource timing", flow, listOf("duration", "resources", "transferBytes", "zeroTransfer").associateWith { event.optLong(it).toString() })
                }
            }
        }
    }

    private inner class Client : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val uri = request.url
            if (isVtop(uri)) return false
            val scheme = uri.scheme?.lowercase()
            if (scheme !in SAFE_SCHEMES) {
                Log.warn(SRC, "blocked scheme", flow, mapOf("scheme" to scheme.orEmpty(), "main" to request.isForMainFrame.toString()))
                return true
            }
            Log.info(SRC, "left VTOP", flow, mapOf("host" to uri.host.orEmpty(), "main" to request.isForMainFrame.toString()))
            // Only a page the student opened goes to the browser; other frames stay blocked.
            if (request.isForMainFrame) {
                try {
                    view.context.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                } catch (_: ActivityNotFoundException) {
                    showToast("Can't open link", "No app on this phone opens it.", tone = ToastTone.Error)
                }
            }
            return true
        }

        override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
            if (this@VtopBrowser.view !== view) return
            pageStart = SystemClock.elapsedRealtime()
            pageLoading = true
            requests = 0
            progress = 0
            error = null
            innerAtTop = true
            if (isVtop(Uri.parse(url))) inject(view)
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
            if (this@VtopBrowser.view !== view) return
            stepBack()
        }

        override fun onPageCommitVisible(view: WebView, url: String) {
            if (this@VtopBrowser.view !== view) return
            hasContent = true
            if (isVtop(Uri.parse(url))) inject(view)
        }

        override fun onPageFinished(view: WebView, url: String) {
            if (this@VtopBrowser.view !== view) return
            pageLoading = false
            reloading = false
            hasContent = true
            val uri = Uri.parse(url)
            if (!isVtop(uri)) return
            val path = uri.path.orEmpty()
            val files = assets?.summary().orEmpty()
            if (path.startsWith("/vtop/login")) {
                Log.info(SRC, "login page", flow, mapOf("path" to path))
                return onLoginPage()
            }
            Log.info(SRC, "page loaded", flow, mapOf("path" to path, "ms" to (SystemClock.elapsedRealtime() - pageStart).toString()) + files)
            inject(view)
            view.evaluateJavascript(VtopScripts.AUTHENTICATED) { signedIn ->
                if (this@VtopBrowser.view !== view || signedIn != "true") return@evaluateJavascript
                onAuthenticated()
                reopen?.takeIf { it.url.isNotEmpty() }?.let {
                    Log.info(SRC, "reopen page", flow, mapOf("menu" to pathOf(it.url)))
                    openMenu(it.url)
                }
                reopen = null
            }
        }

        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
            assets?.serve(request, userAgent)

        override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
            if (this@VtopBrowser.view !== view) return
            Log.warn(SRC, "load failed", flow, mapOf("path" to pathOf(request.url), "code" to error.errorCode.toString(), "main" to request.isForMainFrame.toString()))
            if (request.isForMainFrame) {
                pageLoading = false
                reloading = false
                this@VtopBrowser.error = "Couldn't load VTOP. Check your internet connection and try again."
            }
        }

        override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, response: WebResourceResponse) {
            if (this@VtopBrowser.view !== view) return
            Log.warn(SRC, "http error", flow, mapOf("path" to pathOf(request.url), "status" to response.statusCode.toString(), "main" to request.isForMainFrame.toString()))
            if (request.isForMainFrame) error = "VTOP had a problem loading this page. Try going back to Home."
        }

        // Handling this keeps Android from killing the whole app with the page's process.
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            if (this@VtopBrowser.view !== view) return true
            Log.warn(SRC, "render process gone", flow, mapOf("crash" to detail.didCrash().toString()))
            onLost()
            return true
        }
    }

    companion object {
        const val SRC = "ui.vtop"
        private val SAFE_SCHEMES = setOf("https", "http", "mailto", "tel")

        fun isVtop(uri: Uri) = uri.scheme == "https" && uri.host == Uri.parse(VtopScripts.ORIGIN).host

        /** A URL for logs: its path only, never the query (VTOP puts tokens there). */
        fun pathOf(url: String): String = Uri.parse(url).path.orEmpty()
        fun pathOf(uri: Uri): String = uri.path.orEmpty()
    }
}
