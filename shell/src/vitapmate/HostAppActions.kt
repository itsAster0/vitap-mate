package vitapmate

import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Sparkles
import kotlinx.coroutines.launch
import vitapmate.core.ConfigPreviewKind
import vitapmate.core.CustomRow
import vitapmate.data.AppScope
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.features.developer.UpdatePreviewKind
import vitapmate.features.docs.MessTimingsSheet
import vitapmate.features.docs.messTimingsSummary
import vitapmate.features.login.OtpAutofillSheet
import vitapmate.features.settings.AppIcon
import vitapmate.features.settings.SettingsEnv

/** In-app update banner state surfaced by the host store (Google Play on Android) or remote client config. */
sealed interface UpdatePill {
    data object Available : UpdatePill
    data class Downloading(val fraction: Float) : UpdatePill
    data object Ready : UpdatePill
    data class RemoteAvailable(
        val version: String?,
        val note: String?,
        val url: String,
        val isSideload: Boolean,
    ) : UpdatePill
}

/**
 * Platform host services and lifecycle hooks needed by the shared Compose shell (`App`, `Shell`,
 * `Onboarding`, `MoreScreen`, `UpdatesScreen`, `UpdatePill`, `UpdateRequired`).
 *
 * Every method has a safe no-op default so non-Android targets (such as iOS) and previews can
 * compose the entire shell without Play, Firebase, WorkManager, or Android Activity APIs.
 */
interface HostAppActions {
    val appVersionName: String get() = ""
    val appVersionCode: Long get() = Long.MAX_VALUE
    val appFontRes: Int get() = 0
    val platformName: String get() = "Android"
    val osVersion: String get() = ""

    val updatePill: UpdatePill? get() = null
    val updateBlocked: Boolean get() = false
    val updateStoreName: String get() = "App Store"

    /**
     * Back for pushed screens comes through [HostBackHandler] (the browser's Back), because
     * NavDisplay's own back hook only hears the system back of Android and iOS.
     */
    val routesStackBack: Boolean get() = false

    suspend fun followPush() = Unit
    fun syncNow() = Unit
    fun notifyTest() = Unit
    fun previewLiveUpdates() = Unit
    fun previewUpdate(kind: UpdatePreviewKind) = Unit
    fun previewConfig(kind: ConfigPreviewKind) {
        AppScope.launch {
            attempt { coreFlow("dev.config_preview") { core, f -> core.setConfigPreview(f, kind) } }
        }
    }
    suspend fun nextBackgroundSyncAt(): Long? = null

    fun startUpdate() = Unit
    fun completeUpdate() = Unit
    fun dismissUpdate() = Unit
    fun openUpdateUrl(url: String) = Unit
    suspend fun openStoreForUpdate() = Unit

    fun makeSettingsEnv(): SettingsEnv = buildSettingsEnv(
        extraCustomRow = { id -> HostSettingRow(id) },
    )

    @Composable
    fun HostBackHandler(enabled: Boolean = true, onBack: () -> Unit) = Unit

    @Composable
    fun ReportAppDrawn(ready: () -> Boolean) = Unit

    @Composable
    fun HostSettingRow(id: CustomRow) = Unit

    @Composable
    fun AppBrandIcon(modifier: Modifier, tint: Color) {
        Icon(Lucide.Sparkles, null, modifier, tint = tint)
    }
}

val DefaultHostAppActions: HostAppActions = object : HostAppActions {}

val LocalHostAppActions = staticCompositionLocalOf<HostAppActions> { DefaultHostAppActions }

/** Shared [SettingsEnv] builder that wires cross-feature hooks once for every platform host. */
fun buildSettingsEnv(
    classModeSupported: () -> Boolean = { false },
    classModeGranted: () -> Boolean = { false },
    allowClassMode: () -> Unit = {},
    liveUpdatesSupported: () -> Boolean = { false },
    liveUpdatesPromotable: () -> Boolean = { false },
    refreshLiveUpdates: suspend (String) -> Unit = {},
    syncAvailable: () -> Boolean = { false },
    applySync: () -> Unit = {},
    refreshWidgets: suspend () -> Unit = {},
    onInsightsChanged: suspend () -> Unit = {},
    extraCustomRow: @Composable (CustomRow) -> Unit = {},
    launcherForeground: Int = 0,
    launcherForegroundLight: Int = 0,
    splashStyle: (AppIcon) -> Int = { 0 },
): SettingsEnv = SettingsEnv(
    classModeSupported = classModeSupported,
    classModeGranted = classModeGranted,
    allowClassMode = allowClassMode,
    liveUpdatesSupported = liveUpdatesSupported,
    liveUpdatesPromotable = liveUpdatesPromotable,
    refreshLiveUpdates = refreshLiveUpdates,
    syncAvailable = syncAvailable,
    applySync = applySync,
    refreshWidgets = refreshWidgets,
    onInsightsChanged = onInsightsChanged,
    otpAutofillSheet = { onDismiss -> OtpAutofillSheet(onDismiss) },
    messTimingsSummary = { messTimingsSummary() },
    messTimingsSheet = { onDismiss -> MessTimingsSheet(onDismiss) },
    extraCustomRow = extraCustomRow,
    navTabs = { navTabs },
    tabChoices = tabChoices,
    featureById = ::featureById,
    featureAvailable = ::available,
    messOrExamsId = MessOrExams.ID,
    appVersion = { rememberAppVersion() },
    launcherForeground = launcherForeground,
    launcherForegroundLight = launcherForegroundLight,
    splashStyle = splashStyle,
)
