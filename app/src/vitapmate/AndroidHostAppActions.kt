package vitapmate

import android.app.Activity
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.ReportDrawnWhen
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import vitapmate.core.CustomRow
import vitapmate.features.developer.UpdatePreviewKind
import vitapmate.features.settings.AppIcon
import vitapmate.features.settings.SettingsEnv

/** Android implementation of [HostAppActions] backed by Play, Firebase, WorkManager, and Activity APIs. */
class AndroidHostAppActions(private val activity: Activity) : HostAppActions {
    private val appContext = activity.applicationContext

    private val packageInfo by lazy {
        runCatching { appContext.packageManager.getPackageInfo(appContext.packageName, 0) }.getOrNull()
    }

    override val appVersionName: String
        get() = packageInfo?.versionName?.takeIf { it != "unspecified" }.orEmpty()

    override val appVersionCode: Long
        get() = packageInfo?.let { info ->
            if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else @Suppress("DEPRECATION") info.versionCode.toLong()
        } ?: Long.MAX_VALUE

    override val appFontRes: Int
        get() = R.font.google_sans_flex

    override val updatePill: UpdatePill?
        get() = PlayUpdate.pill

    override val updateBlocked: Boolean
        get() = PlayUpdate.blocked

    override val updateStoreName: String
        get() = "Google Play"

    override suspend fun followPush() {
        Push.follow(appContext)
    }

    override fun syncNow() {
        BackgroundSync.runNow(activity)
    }

    override fun notifyTest() {
        BackgroundSync.notifyTest(activity)
    }

    override fun previewLiveUpdates() {
        LiveUpdates.preview(activity)
    }

    override fun previewUpdate(kind: UpdatePreviewKind) {
        when (kind) {
            UpdatePreviewKind.AVAILABLE -> PlayUpdate.preview(UpdatePill.Available)
            UpdatePreviewKind.READY -> PlayUpdate.preview(UpdatePill.Ready)
            UpdatePreviewKind.BLOCKED -> PlayUpdate.preview(null, blocked = true)
        }
    }

    override suspend fun nextBackgroundSyncAt(): Long? = BackgroundSync.nextRunAt(activity)

    override fun startUpdate() {
        PlayUpdate.update(activity)
    }

    override fun completeUpdate() {
        PlayUpdate.restart()
    }

    override fun dismissUpdate() {
        PlayUpdate.dismiss()
    }

    override suspend fun openStoreForUpdate() {
        PlayUpdate.updateNow(activity).join()
    }

    override fun makeSettingsEnv(): SettingsEnv = buildSettingsEnv(
        classModeSupported = ClassMode::supported,
        classModeGranted = { ClassMode.granted(appContext) },
        allowClassMode = { ClassMode.allow(activity) },
        liveUpdatesSupported = LiveUpdates::supported,
        liveUpdatesPromotable = { LiveUpdates.promotable(appContext) },
        refreshLiveUpdates = { trigger -> LiveUpdates.refresh(appContext, trigger); LiveUpdates.outings(appContext, trigger) },
        syncAvailable = BackgroundSync::available,
        applySync = { BackgroundSync.apply(appContext) },
        refreshWidgets = { Widgets.refresh(appContext) },
        onInsightsChanged = {
            Widgets.refresh(appContext)
            LiveUpdates.refresh(appContext, "settings.insights")
            ClassMode.refresh(appContext, "classmode.insights")
            CalendarSync.sync(appContext, "calendar.insights")
        },
        extraCustomRow = { id -> HostSettingRow(id) },
        launcherForeground = R.drawable.ic_launcher_foreground,
        launcherForegroundLight = R.drawable.ic_launcher_foreground_light,
        splashStyle = ::splashStyleOf,
    )

    @Composable
    override fun HostBackHandler(enabled: Boolean, onBack: () -> Unit) {
        BackHandler(enabled = enabled, onBack = onBack)
    }

    @Composable
    override fun ReportAppDrawn(ready: () -> Boolean) {
        ReportDrawnWhen(ready)
    }

    @Composable
    override fun HostSettingRow(id: CustomRow) {
        when (id) {
            CustomRow.CLASS_MODE -> ClassModeSetting()
            CustomRow.ASSISTANT -> AssistantSetting()
            CustomRow.CALENDAR -> CalendarSync.Setting()
            else -> Unit
        }
    }

    @Composable
    override fun AppBrandIcon(modifier: Modifier, tint: Color) {
        Icon(painterResource(R.drawable.ic_notification), null, modifier, tint = tint)
    }
}

internal fun splashStyleOf(icon: AppIcon): Int = when (icon) {
    AppIcon.Yellow -> 0
    AppIcon.Orange -> R.style.Splash_Orange
    AppIcon.Green -> R.style.Splash_Green
    AppIcon.Blue -> R.style.Splash_Blue
    AppIcon.White -> R.style.Splash_White
}
