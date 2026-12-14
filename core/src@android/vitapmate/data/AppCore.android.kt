package vitapmate.data

import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Build
import kotlin.concurrent.thread
import kotlinx.coroutines.runBlocking
import vitapmate.core.Core
import vitapmate.core.DevConfig
import vitapmate.core.InstallChannel
import vitapmate.core.PlatformConfig
import vitapmate.core.TunableKey
import vitapmate.core.obsInit
import vitapmate.host.AndroidNetPort
import vitapmate.host.AndroidSecretPort
import vitapmate.host.AndroidSystemPort
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.observability.StateDump
import vitapmate.platform.AndroidPlatformServices

actual object AppCore : CoreHolder() {
    fun start(context: Context) {
        if (!firstStart()) return
        Log.catchUncaught()
        val app = context.applicationContext
        AndroidPlatformServices.install(app)
        val system = AndroidSystemPort(app, ::cleanUp)
        systemPort = system
        Inspector.attach(app.cacheDir.path)
        StateDump.register(app, Settings::snapshot)
        Docs.init(app)
        // Cold-start .so load and settings.json stay off Main.
        thread(name = "core-init") { runBlocking { boot(app.cacheDir.path) { open(app, system) } } }
    }

    private suspend fun open(app: Context, system: AndroidSystemPort): Core {
        Settings.load(app)
        VtopCookies.init(app.filesDir)
        obsInit(app.cacheDir.path)
        // Debuggable builds allow Developer server overrides; never enabled in release.
        val debuggable = app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
        val s = Settings.current
        val engine = s.httpEngine && !s.inspectTraffic && Build.VERSION.SDK_INT >= 34
        Log.info("core", "http transport", fields = mapOf("stack" to if (engine) "httpengine" else "urlconnection"))
        val net = AndroidNetPort(app, useHttpEngine = engine, inspectTraffic = s.inspectTraffic)
        val packageInfo = runCatching { app.packageManager.getPackageInfo(app.packageName, 0) }.getOrNull()
        val appVersionCode = packageInfo?.let { info ->
            if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else @Suppress("DEPRECATION") info.versionCode.toLong()
        }?.coerceAtLeast(0L)?.toULong() ?: 0uL
        val appVersionName = packageInfo?.versionName?.takeIf { it != "unspecified" }.orEmpty()
        val installChannel = if (debuggable) {
            InstallChannel.DEBUG
        } else {
            val installer = runCatching {
                if (Build.VERSION.SDK_INT >= 30) {
                    app.packageManager.getInstallSourceInfo(app.packageName).installingPackageName
                } else {
                    @Suppress("DEPRECATION")
                    app.packageManager.getInstallerPackageName(app.packageName)
                }
            }.getOrNull()
            if (installer == "com.android.vending") InstallChannel.PLAY else InstallChannel.SIDELOAD
        }
        val config = PlatformConfig(
            dev = DevConfig(s.tunable(TunableKey.SESSION_REUSE).toUInt(), s.tunable(TunableKey.VTOP_TIMEOUT).toUInt(), debuggable, clockShiftMin),
            deviceLabel = if (Build.MODEL.startsWith(Build.MANUFACTURER, ignoreCase = true)) Build.MODEL else "${Build.MANUFACTURER} ${Build.MODEL}",
            appVersionCode = appVersionCode,
            appVersionName = appVersionName,
            installChannel = installChannel,
            proxyOnlyOrigin = null,
        )
        return create { id ->
            Core(id, app.filesDir.path, app.cacheDir.path, config, net, VtopCookies, AndroidSecretPort, system).also(net::attach)
        }
    }
}
