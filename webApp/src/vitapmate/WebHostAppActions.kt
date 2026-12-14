@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import vitapmate.observability.Log

/**
 * Browser host for the shared shell. Updates come from the service worker (index.html announces
 * a waiting one), Back is the browser's history, and the HTML splash stays until the first real frame.
 */
object WebHostAppActions : HostAppActions {
    override val appVersionName: String = metaContent("vitapmate-version")
    override val appVersionCode: Long = metaContent("vitapmate-build").toLongOrNull() ?: Long.MAX_VALUE
    override val platformName: String = "Web"
    override val osVersion: String = browserPlatform()
    override val updateStoreName: String = "Browser"
    override val routesStackBack: Boolean = true

    private var updateWaiting by mutableStateOf(swUpdateWaiting())
    private var updateDismissed by mutableStateOf(false)

    init {
        onSwUpdate { updateWaiting = true }
    }

    override val updatePill: UpdatePill?
        get() = if (updateWaiting && !updateDismissed) UpdatePill.Ready else null

    override fun completeUpdate() {
        Log.info("ui.update", "apply waiting service worker")
        applySwUpdate()
    }

    override fun dismissUpdate() {
        updateDismissed = true
    }

    override fun openUpdateUrl(url: String) = openInNewTab(url)

    override suspend fun openStoreForUpdate() = applySwUpdate()

    @Composable
    override fun HostBackHandler(enabled: Boolean, onBack: () -> Unit) {
        val current by rememberUpdatedState(onBack)
        val entry = remember { BrowserBack.Entry { current() } }
        SideEffect { entry.enabled = enabled }
        DisposableEffect(entry) {
            BrowserBack.entries += entry
            onDispose { BrowserBack.entries -= entry }
        }
    }

    /** Keeps one history entry above the page while any back handler is on; see [BrowserBack]. */
    @Composable
    fun BindBrowserBack() {
        LaunchedEffect(Unit) {
            onPopState { onGuard -> BrowserBack.popped(onGuard) }
            snapshotFlow { BrowserBack.wanted }.collect { BrowserBack.sync() }
        }
    }

    @Composable
    override fun ReportAppDrawn(ready: () -> Boolean) {
        // App's lambda reads a value of its own composition, so it is asked each time App recomposes.
        val isReady = ready()
        LaunchedEffect(isReady) {
            if (!isReady) return@LaunchedEffect
            withFrameNanos {}
            hideSplash()
        }
    }
}

/**
 * The browser's Back as the app's back. While any [HostBackHandler] is on, one extra history
 * entry ("guard") sits above the page: Back pops it, we run the newest handler and put the guard
 * back if one is still on. With none on, the guard is taken off so Back leaves the app as usual.
 */
private object BrowserBack {
    class Entry(val onBack: () -> Unit) {
        var enabled by mutableStateOf(false)
    }

    val entries = mutableStateListOf<Entry>()
    val wanted get() = entries.any { it.enabled }
    private var guarded = hasGuard()
    private var dropping = false

    fun sync() {
        when {
            wanted && !guarded -> {
                pushGuard()
                guarded = true
            }
            !wanted && guarded && !dropping -> {
                dropping = true
                historyBack()
            }
        }
    }

    /** [onGuard]: Forward brought the guard back, which is no Back. */
    fun popped(onGuard: Boolean) {
        guarded = onGuard
        if (onGuard) return sync()
        if (dropping) {
            dropping = false
            // A handler came back on while the guard was leaving.
            sync()
            return
        }
        entries.lastOrNull { it.enabled }?.onBack?.invoke()
        sync()
    }
}

@Suppress("UnusedParameter") // The JavaScript body reads it.
private fun metaContent(name: String): String = js(
    "(document.querySelector('meta[name=\"' + name + '\"]') || {}).content || ''",
)

private fun browserPlatform(): String = js(
    "(navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || ''",
)

@Suppress("UnusedParameter") // The JavaScript body reads it.
private fun openInNewTab(url: String): Unit = js("{ window.open(url, '_blank', 'noopener,noreferrer'); }")

private fun swUpdateWaiting(): Boolean = js("window.__vitapmateSwWaiting === true")

@Suppress("UnusedParameter") // The JavaScript body reads it.
private fun onSwUpdate(onReady: () -> Unit): Unit = js(
    "{ window.addEventListener('vitapmate:sw-update', function () { onReady(); }); }",
)

/** index.html tells the waiting worker to take over and reloads once it controls the page. */
private fun applySwUpdate(): Unit = js("{ window.dispatchEvent(new Event('vitapmate:sw-apply')); }")

private fun hasGuard(): Boolean = js("!!(history.state && history.state.vitapmateBack)")

private fun pushGuard(): Unit = js("{ history.pushState({ vitapmateBack: true }, ''); }")

private fun historyBack(): Unit = js("{ history.back(); }")

@Suppress("UnusedParameter") // The JavaScript body reads it.
private fun onPopState(onPop: (Boolean) -> Unit): Unit = js(
    "{ window.addEventListener('popstate', function (e) { onPop(!!(e.state && e.state.vitapmateBack)); }); }",
)

private fun hideSplash(): Unit = js(
    """{
    var splash = document.getElementById('splash');
    window.dispatchEvent(new Event('vitapmate:drawn'));
    if (!splash) return;
    splash.classList.add('gone');
    setTimeout(function () { splash.remove(); }, 400);
  }""",
)
