package vitapmate

import kotlinx.coroutines.launch
import platform.Foundation.NSBundle
import platform.Foundation.NSNotificationCenter
import platform.UIKit.UIApplicationDidEnterBackgroundNotification
import platform.UIKit.UIApplicationWillEnterForegroundNotification
import platform.UIKit.UIDevice
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.Foreground
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.features.settings.SettingsEnv

/** iOS host implementation of [HostAppActions], matching the shared Compose shell contract. */
object IosHostAppActions : HostAppActions {
    private val info = NSBundle.mainBundle.infoDictionary

    override val appVersionName: String
        get() = info?.get("CFBundleShortVersionString") as? String ?: "3.2.6"

    override val appVersionCode: Long
        get() = (info?.get("CFBundleVersion") as? String)?.toLongOrNull() ?: 3002607L

    override val updateStoreName: String = "App Store"

    override val platformName: String = "iOS"

    override val osVersion: String
        get() = "${UIDevice.currentDevice.systemName} ${UIDevice.currentDevice.systemVersion}"

    override fun makeSettingsEnv(): SettingsEnv = buildSettingsEnv(
        extraCustomRow = { id -> HostSettingRow(id) },
    )
}

private var lifecycleAttached = false

/** Starts Rust [AppCore] and mirrors iOS foreground/background transitions into [Foreground]. */
fun startIosApp() {
    AppCore.startIos()
    if (lifecycleAttached) return
    lifecycleAttached = true
    AppScope.launch { attempt { coreFlow("account.follow") { core, f -> core.followAccount(f) } } }
    Foreground.started()
    val center = NSNotificationCenter.defaultCenter
    center.addObserverForName(
        name = UIApplicationWillEnterForegroundNotification,
        `object` = null,
        queue = null,
    ) { _ ->
        Foreground.started()
    }
    center.addObserverForName(
        name = UIApplicationDidEnterBackgroundNotification,
        `object` = null,
        queue = null,
    ) { _ ->
        Foreground.stopped()
    }
}
