@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.data

import kotlin.js.ExperimentalWasmJsInterop
import kotlinx.coroutines.launch
import vitapmate.platform.IoDispatcher
import vitapmate.core.Core
import vitapmate.core.DevConfig
import vitapmate.core.FsEntry
import vitapmate.core.FsPort
import vitapmate.core.InstallChannel
import vitapmate.core.PlatformCleanup
import vitapmate.core.PlatformConfig
import vitapmate.core.SettingsStore
import vitapmate.core.TunableKey
import vitapmate.core.initVmateWasm as loadVmateWasm
import vitapmate.core.obsInit
import vitapmate.host.WebCookiePort
import vitapmate.host.WebIndexedDb
import vitapmate.host.WebNetPort
import vitapmate.host.WebSecretPort
import vitapmate.host.WebSystemPort
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.platform.WebPlatformServices
import vitapmate.platform.cacheDir
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.filesDir

actual object AppCore : CoreHolder() {
    /** The network port, for [Docs.download]; set before [await] returns. */
    internal var net: WebNetPort? = null
        private set

    /**
     * Async hook to instantiate the Rust WASM module (e.g., `initVmateWasm` from Wave 2A's
     * generated bindings) before [SettingsStore] and [Core] open. Set by `webApp` at boot or
     * replaced directly once Wave 2A's initializer signature is wired in integration.
     */
    var initVmateWasm: (suspend () -> Unit)? = null

    /** Call once when the web app launches. */
    fun startWeb(
        proxyOrigin: String,
        appVersionName: String = "web",
        appVersionCode: ULong = 0uL,
    ) {
        if (!firstStart()) return
        Log.catchUncaught()
        WebPlatformServices.install()
        val system = WebSystemPort { kind ->
            if (kind == PlatformCleanup.STUDENT_FORGOTTEN) deleteAvatars()
            cleanUp(kind)
        }
        systemPort = system
        Inspector.attach(cacheDir)
        val device = webDeviceLabel()
        AppScope.launch(IoDispatcher) {
            boot(cacheDir) { open(proxyOrigin, appVersionName, appVersionCode, device, system) }
        }
    }

    private suspend fun open(
        proxyOrigin: String,
        appVersionName: String,
        appVersionCode: ULong,
        device: String,
        system: WebSystemPort,
    ): Core {
        WebIndexedDb.init()
        WebSecretPort.init()
        // Instantiate the Rust WASM module before any FFI calls.
        (initVmateWasm ?: { loadVmateWasm() }).invoke()
        Docs.init()

        val entries = WebIndexedDb.snapshotAll().map { (path, bytes) -> FsEntry(path, bytes) }
        val s = SettingsStore.readEntries(filesDir, entries)
        AppStore.boot(s)
        obsInit(cacheDir)

        val debug = isWebDebugHost()
        val port = WebNetPort(proxyOrigin = proxyOrigin)
        net = port
        val installChannel = if (debug) InstallChannel.DEBUG else InstallChannel.SIDELOAD
        val config = PlatformConfig(
            dev = DevConfig(
                s.tunable(TunableKey.SESSION_REUSE).toUInt(),
                s.tunable(TunableKey.VTOP_TIMEOUT).toUInt(),
                debug,
                clockShiftMin,
            ),
            deviceLabel = device,
            appVersionCode = appVersionCode,
            appVersionName = appVersionName,
            installChannel = installChannel,
            proxyOnlyOrigin = proxyOrigin.ifBlank { null },
        )
        val fsPort = object : FsPort {
            override fun onWrite(path: String, bytes: ByteArray) = WebIndexedDb.writeSync(path, bytes)
            override fun onRemove(path: String) {
                WebIndexedDb.deleteSync(path)
            }
            override fun onRemoveDir(path: String) = WebIndexedDb.deletePrefixSync(path)
        }
        return create { id ->
            Core(id, filesDir, cacheDir, config, port, WebCookiePort, WebSecretPort, system, fsPort, entries)
                .also { core ->
                    port.attach(core)
                    Settings.attach(core.settingsStore())
                }
        }
    }

    private fun deleteAvatars() {
        WebIndexedDb.listDirSync(filesDir)
            .map { it.first }
            .filter { it.startsWith("avatar-") }
            .forEach { deleteFileIfExists(it) }
    }
}

private fun webDeviceLabel(): String {
    val ua = jsUserAgent().lowercase()
    return when {
        "edg/" in ua -> "Web (Edge)"
        "firefox/" in ua -> "Web (Firefox)"
        "chrome/" in ua || "crios/" in ua -> "Web (Chrome)"
        "safari/" in ua -> "Web (Safari)"
        else -> "Web Browser"
    }
}

private fun isWebDebugHost(): Boolean {
    val host = jsLocationHost().lowercase()
    return host == "localhost" || host == "127.0.0.1" || host == "[::1]"
}

private fun jsUserAgent(): String =
    js("(typeof navigator !== 'undefined' && typeof navigator.userAgent === 'string') ? navigator.userAgent : ''")

private fun jsLocationHost(): String =
    js("(typeof window !== 'undefined' && window.location && typeof window.location.hostname === 'string') ? window.location.hostname : ''")
