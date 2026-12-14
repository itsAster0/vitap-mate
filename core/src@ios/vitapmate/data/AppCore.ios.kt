@file:OptIn(ExperimentalForeignApi::class, ExperimentalNativeApi::class)

package vitapmate.data

import kotlin.concurrent.Volatile
import kotlin.experimental.ExperimentalNativeApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import platform.Foundation.NSBundle
import platform.Foundation.NSFileManager
import platform.UIKit.UIDevice
import vitapmate.core.Core
import vitapmate.core.DevConfig
import vitapmate.core.InstallChannel
import vitapmate.core.PlatformCleanup
import vitapmate.core.PlatformConfig
import vitapmate.core.TunableKey
import vitapmate.core.obsInit
import vitapmate.host.IosCookiePort
import vitapmate.host.IosNetPort
import vitapmate.host.IosSecretPort
import vitapmate.host.IosSystemPort
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.platform.IosPlatformServices
import vitapmate.platform.cacheDir
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.filesDir

actual object AppCore : CoreHolder() {
    /** The network port, for [Docs.download]; set before [await] returns. */
    @Volatile internal var net: IosNetPort? = null
        private set

    /** Call once on the main thread, as the app launches. */
    fun startIos() {
        if (!firstStart()) return
        Log.catchUncaught()
        IosPlatformServices.install()
        val system = IosSystemPort { kind ->
            if (kind == PlatformCleanup.STUDENT_FORGOTTEN) deleteAvatars()
            cleanUp(kind)
        }
        systemPort = system
        Inspector.attach(cacheDir)
        Docs.init()
        val device = UIDevice.currentDevice.model
        AppScope.launch(Dispatchers.IO) { boot(cacheDir) { open(device, system) } }
    }

    private suspend fun open(device: String, system: IosSystemPort): Core {
        Settings.load(filesDir)
        obsInit(cacheDir)
        val debug = kotlin.native.Platform.isDebugBinary
        val s = Settings.current
        val port = IosNetPort(inspectTraffic = s.inspectTraffic)
        net = port
        val info = NSBundle.mainBundle.infoDictionary
        val appVersionCode = (info?.get("CFBundleVersion") as? String)?.toULongOrNull() ?: 0uL
        val appVersionName = (info?.get("CFBundleShortVersionString") as? String).orEmpty()
        val installChannel = if (debug) InstallChannel.DEBUG else InstallChannel.PLAY
        val config = PlatformConfig(
            // Debug builds allow Developer server overrides; never enabled in release.
            dev = DevConfig(s.tunable(TunableKey.SESSION_REUSE).toUInt(), s.tunable(TunableKey.VTOP_TIMEOUT).toUInt(), debug, clockShiftMin),
            deviceLabel = device,
            appVersionCode = appVersionCode,
            appVersionName = appVersionName,
            installChannel = installChannel,
            proxyOnlyOrigin = null,
        )
        return create { id ->
            Core(id, filesDir, cacheDir, config, port, IosCookiePort, IosSecretPort, system).also(port::attach)
        }
    }

    /** Rust deletes the photo by its saved path, which on iOS is only a name (Documents moves with app updates). */
    private fun deleteAvatars() {
        NSFileManager.defaultManager.contentsOfDirectoryAtPath(filesDir, error = null).orEmpty()
            .filterIsInstance<String>()
            .filter { it.startsWith("avatar-") }
            .forEach { deleteFileIfExists(it) }
    }
}
