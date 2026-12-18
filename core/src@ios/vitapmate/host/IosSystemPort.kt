@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.host

import kotlin.concurrent.Volatile
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.alloc
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.value
import platform.CoreFoundation.CFRelease
import platform.Foundation.CFBridgingRelease
import platform.Foundation.NSBundle
import platform.Foundation.NSData
import platform.Foundation.NSURL
import platform.Foundation.dataWithContentsOfFile
import platform.Network.nw_interface_type_cellular
import platform.Network.nw_interface_type_wifi
import platform.Network.nw_path_get_status
import platform.Network.nw_path_is_constrained
import platform.Network.nw_path_is_expensive
import platform.Network.nw_path_monitor_cancel
import platform.Network.nw_path_monitor_create
import platform.Network.nw_path_monitor_set_queue
import platform.Network.nw_path_monitor_set_update_handler
import platform.Network.nw_path_monitor_start
import platform.Network.nw_path_status_satisfied
import platform.Network.nw_path_uses_interface_type
import platform.Security.SecCertificateCopyData
import platform.Security.SecPolicyCreateBasicX509
import platform.Security.SecTrustCreateWithCertificates
import platform.Security.SecTrustEvaluateWithError
import platform.Security.SecTrustGetCertificateAtIndex
import platform.Security.SecTrustGetCertificateCount
import platform.Security.SecTrustRefVar
import platform.Security.SecTrustSetNetworkFetchAllowed
import platform.UIKit.UIApplication
import platform.darwin.DISPATCH_TIME_NOW
import platform.darwin.NSEC_PER_SEC
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_global_queue
import platform.darwin.dispatch_get_main_queue
import platform.darwin.dispatch_semaphore_create
import platform.darwin.dispatch_semaphore_signal
import platform.darwin.dispatch_semaphore_wait
import platform.darwin.dispatch_time
import vitapmate.core.PlatformCleanup
import vitapmate.core.ProofConnectivity
import vitapmate.core.SystemPort
import vitapmate.observability.Log

/** iOS [SystemPort]: opens links, reads the network path, finds VTOP's root for account proofs, cleans up. */
class IosSystemPort(private val onCleanup: (PlatformCleanup) -> Unit = {}) : SystemPort {
    override fun openUrl(url: String) {
        val link = NSURL.URLWithString(url)
        val scheme = link?.scheme?.lowercase()
        if (link == null || (scheme != "http" && scheme != "https")) {
            Log.warn("core", "refused link with scheme: ${scheme ?: "none"}")
            return
        }
        dispatch_async(dispatch_get_main_queue()) {
            UIApplication.sharedApplication.openURL(link, emptyMap<Any?, Any>()) { opened ->
                if (!opened) Log.warn("core", "link not opened")
            }
        }
    }

    /** The path right now: a monitor's first update, which comes at once. */
    override fun connectivity(): ProofConnectivity {
        val first = FirstPath()
        val ready = dispatch_semaphore_create(0)
        val monitor = nw_path_monitor_create()
        nw_path_monitor_set_queue(monitor, dispatch_get_global_queue(0, 0u))
        nw_path_monitor_set_update_handler(monitor) { path ->
            val online = nw_path_get_status(path) == nw_path_status_satisfied
            val expensive = nw_path_is_expensive(path)
            first.value = ProofConnectivity(
                unmetered = online && !expensive && !nw_path_is_constrained(path),
                validated = online,
                // A VPN hides the interface under it; cellular then shows only as expensive.
                cellular = nw_path_uses_interface_type(path, nw_interface_type_cellular) ||
                    (expensive && !nw_path_uses_interface_type(path, nw_interface_type_wifi)),
            )
            dispatch_semaphore_signal(ready)
        }
        nw_path_monitor_start(monitor)
        dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC.toLong()))
        nw_path_monitor_cancel(monitor)
        return first.value
    }

    private class FirstPath {
        @Volatile var value = ProofConnectivity(unmetered = false, validated = false, cellular = false)
    }

    /**
     * iOS doesn't list its roots, so this is the one root in Apple's store that VTOP's intermediate
     * leads to. A debugging proxy's CA can't be it: it never signed that intermediate.
     *
     * shortcut: covers VTOP's current CA only; bundle a root list in Rust when VTOP changes CA.
     */
    override fun trustRoots(): List<ByteArray> = memScoped {
        val out = alloc<SecTrustRefVar>()
        val policy = SecPolicyCreateBasicX509()
        SecTrustCreateWithCertificates(vtopIntermediate, policy, out.ptr)
        CFRelease(policy)
        val trust = out.value ?: return emptyList()
        SecTrustSetNetworkFetchAllowed(trust, false)
        val root = if (SecTrustEvaluateWithError(trust, null)) {
            SecTrustGetCertificateAtIndex(trust, SecTrustGetCertificateCount(trust) - 1)
        } else {
            null
        }
        val der = root?.let { CFBridgingRelease(SecCertificateCopyData(it)) as? NSData }
        CFRelease(trust)
        if (der == null) Log.warn("proof", "VTOP's root is not in the system store")
        listOfNotNull(der?.toByteArray())
    }

    override fun factoryPack(): ByteArray? =
        NSBundle.mainBundle.pathForResource("factory_pack", "tgz")
            ?.let { NSData.dataWithContentsOfFile(it)?.toByteArray() }

    override fun onPlatformCleanup(kind: PlatformCleanup) {
        if (kind == PlatformCleanup.CLEAR_WEB_VIEW_COOKIES) IosCookiePort.clear()
        runCatching { onCleanup(kind) }
            .onFailure { Log.warn("host", "platform cleanup $kind failed: ${it::class.simpleName}") }
    }
}
