package vitapmate.features.settings

import android.content.Context
import androidx.annotation.DrawableRes
import androidx.annotation.StyleRes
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
    val classModeGranted: (Context) -> Boolean,
    val allowClassMode: (Context) -> Unit,
    val liveUpdatesSupported: () -> Boolean,
    val liveUpdatesPromotable: (Context) -> Boolean,
    val refreshLiveUpdates: suspend (Context, String) -> Unit,
    val syncAvailable: () -> Boolean,
    val applySync: (Context) -> Unit,
    val refreshWidgets: suspend (Context) -> Unit,
    val onInsightsChanged: suspend (Context) -> Unit,
    val otpAutofillSheet: @Composable (onDismiss: () -> Unit) -> Unit,
    val messTimingsSummary: @Composable () -> String,
    val messTimingsSheet: @Composable (onDismiss: () -> Unit) -> Unit,
    val extraCustomRow: @Composable (CustomRow) -> Unit,
    val navTabs: () -> List<String>,
    val tabChoices: List<Feature>,
    val featureById: (String) -> Feature?,
    val featureAvailable: (Feature) -> Boolean,
    val messOrExamsId: String,
    @DrawableRes val launcherForeground: Int,
    @DrawableRes val launcherForegroundLight: Int,
    @StyleRes val splashStyle: (AppIcon) -> Int,
)

val LocalSettingsEnv = staticCompositionLocalOf<SettingsEnv> { error("no SettingsEnv") }
