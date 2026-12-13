package vitapmate.features.settings

import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import vitapmate.core.CustomRow
import vitapmate.ui.Feature

/**
 * Platform services, app-level resources and cross-feature sheets that the app composition root
 * supplies to `features/settings`, so settings never depends on `app/` or sibling features.
 */
class SettingsEnv(
    val classModeSupported: () -> Boolean,
    val classModeGranted: () -> Boolean,
    val allowClassMode: () -> Unit,
    val liveUpdatesSupported: () -> Boolean,
    val liveUpdatesPromotable: () -> Boolean,
    val refreshLiveUpdates: suspend (String) -> Unit,
    val syncAvailable: () -> Boolean,
    val applySync: () -> Unit,
    val refreshWidgets: suspend () -> Unit,
    val onInsightsChanged: suspend () -> Unit,
    val otpAutofillSheet: @Composable (onDismiss: () -> Unit) -> Unit,
    val messTimingsSummary: @Composable () -> String,
    val messTimingsSheet: @Composable (onDismiss: () -> Unit) -> Unit,
    val extraCustomRow: @Composable (CustomRow) -> Unit,
    val navTabs: () -> List<String>,
    val tabChoices: List<Feature>,
    val featureById: (String) -> Feature?,
    val featureAvailable: (Feature) -> Boolean,
    val messOrExamsId: String,
    val appVersion: @Composable () -> String? = { null },
    val launcherForeground: Int = 0,
    val launcherForegroundLight: Int = 0,
    val splashStyle: (AppIcon) -> Int = { 0 },
)

val LocalSettingsEnv = staticCompositionLocalOf<SettingsEnv> { error("no SettingsEnv") }
