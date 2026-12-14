@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.host

import kotlin.js.ExperimentalWasmJsInterop
import vitapmate.core.PlatformCleanup
import vitapmate.core.ProofConnectivity
import vitapmate.core.SystemPort
import vitapmate.observability.Log

/**
 * Web [SystemPort]: opens validated `http(s)` links in a new tab, reports browser connectivity,
 * returns no OS trust roots (on `wasm32`, `vtop-proof` uses bundled `webpki-roots` +
 * `SECTIGO_DV_R36`), and runs cleanup hooks.
 */
class WebSystemPort(private val onCleanup: (PlatformCleanup) -> Unit = {}) : SystemPort {
    override fun openUrl(url: String) {
        val scheme = url.substringBefore(':', missingDelimiterValue = "").lowercase()
        if (scheme != "http" && scheme != "https") {
            Log.warn("core", "refused link with scheme: ${scheme.ifEmpty { "none" }}")
            return
        }
        runCatching { jsWindowOpen(url) }
            .onFailure { Log.warn("core", "link not opened: ${it::class.simpleName}") }
    }

    override fun connectivity(): ProofConnectivity {
        val online = jsIsOnline()
        val connType = jsConnectionType().lowercase()
        val effectiveType = jsConnectionEffectiveType().lowercase()
        val saveData = jsConnectionSaveData()
        val cellular = connType == "cellular" || effectiveType in CELLULAR_EFFECTIVE_TYPES
        return ProofConnectivity(
            unmetered = online && !cellular && !saveData,
            validated = online,
            cellular = cellular,
        )
    }

    /** On `wasm32`, `vtop-proof` uses bundled `webpki-roots` + `SECTIGO_DV_R36`. */
    override fun trustRoots(): List<ByteArray> = emptyList()

    override fun onPlatformCleanup(kind: PlatformCleanup) {
        if (kind == PlatformCleanup.CLEAR_WEB_VIEW_COOKIES || kind == PlatformCleanup.STUDENT_FORGOTTEN) {
            WebCookiePort.clear()
        }
        runCatching { onCleanup(kind) }
            .onFailure { Log.warn("host", "platform cleanup $kind failed: ${it::class.simpleName}") }
    }

    private companion object {
        val CELLULAR_EFFECTIVE_TYPES = setOf("slow-2g", "2g", "3g")
    }
}

@Suppress("UnusedParameter")
private fun jsWindowOpen(url: String): Unit =
    js("{ if (typeof window !== 'undefined') window.open(url, '_blank', 'noopener,noreferrer'); }")

private fun jsIsOnline(): Boolean =
    js("(typeof navigator === 'undefined' || navigator.onLine !== false)")

private fun jsConnectionType(): String =
    js("(typeof navigator !== 'undefined' && navigator.connection && typeof navigator.connection.type === 'string') ? navigator.connection.type : ''")

private fun jsConnectionEffectiveType(): String =
    js("(typeof navigator !== 'undefined' && navigator.connection && typeof navigator.connection.effectiveType === 'string') ? navigator.connection.effectiveType : ''")

private fun jsConnectionSaveData(): Boolean =
    js("(typeof navigator !== 'undefined' && navigator.connection && navigator.connection.saveData === true)")
