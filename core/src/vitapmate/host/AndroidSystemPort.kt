package vitapmate.host

import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.webkit.CookieManager
import java.security.KeyStore
import vitapmate.core.SystemPort
import vitapmate.core.PlatformCleanup
import vitapmate.core.ProofConnectivity
import vitapmate.observability.Log

/**
 * Android OS integration port ([SystemPort]): opens URLs in the browser, reads active network
 * capabilities, exports system CA trust roots for TLSNotary proofs, and handles platform cleanup
 * hooks requested by Rust. Never throws across FFI.
 */
class AndroidSystemPort(
    private val context: Context,
    private val onCleanup: (PlatformCleanup) -> Unit = {},
) : SystemPort {
    override fun openUrl(url: String) {
        runCatching {
            val uri = Uri.parse(url)
            val scheme = uri.scheme?.lowercase()
            if (scheme != "http" && scheme != "https") {
                Log.warn("core", "refused link with scheme: ${scheme ?: "none"}")
                return
            }
            context.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }.onFailure { Log.warn("core", "link not opened: ${it::class.simpleName}") }
    }

    override fun connectivity(): ProofConnectivity {
        val manager = context.getSystemService(ConnectivityManager::class.java)
            ?: return ProofConnectivity(unmetered = false, validated = false, cellular = false)
        val caps = manager.getNetworkCapabilities(manager.activeNetwork)
            ?: return ProofConnectivity(unmetered = false, validated = false, cellular = false)
        return ProofConnectivity(
            unmetered = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED),
            validated = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED),
            cellular = caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR),
        )
    }

    // System CAs only: a user-added CA (a debugging proxy) must not vouch for VTOP in a proof.
    override fun trustRoots(): List<ByteArray> = runCatching {
        val store = KeyStore.getInstance("AndroidCAStore").apply { load(null) }
        store.aliases().toList().filter { it.startsWith("system:") }.mapNotNull { store.getCertificate(it)?.encoded }
    }.getOrElse { e ->
        // The bundled Sectigo intermediate still lets the proof check VTOP's certificate.
        Log.warn("proof", "system roots unreadable: ${e::class.simpleName}")
        emptyList()
    }

    override fun onPlatformCleanup(kind: PlatformCleanup) {
        when (kind) {
            PlatformCleanup.CLEAR_WEB_VIEW_COOKIES -> {
                runCatching {
                    CookieManager.getInstance().apply {
                        removeAllCookies(null)
                        flush()
                    }
                }.onFailure { Log.warn("host", "web view cookies not cleared: ${it::class.simpleName}") }
            }
            else -> runCatching { onCleanup(kind) }
                .onFailure { Log.warn("host", "platform cleanup $kind failed: ${it::class.simpleName}") }
        }
    }
}
