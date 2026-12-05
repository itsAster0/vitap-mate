package vitapmate.features.settings

import vitapmate.ui.startSafely
import android.content.Context
import android.content.Intent
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import vitapmate.core.CustomRow
import vitapmate.core.SettingsPage
import vitapmate.ui.AppTheme
import vitapmate.ui.GroupItem
import vitapmate.ui.rememberOnResume

/** Onboarding's Live updates group (Rust's rows; nothing before Android 16). */
@Composable
fun LiveUpdatesSetting() = SettingsRows(SettingsPage.LIVE_UPDATES) { if (it == CustomRow.ALLOW_LIVE_UPDATES) AllowLiveUpdates() }

/** Under the Live updates switch while Android doesn't promote the app's notifications: opens that system setting. */
@Composable
fun AllowLiveUpdates() {
    val context = LocalContext.current
    val env = LocalSettingsEnv.current
    val promotable by rememberOnResume(true) { env.liveUpdatesPromotable(context) }
    if (!promotable) GroupItem(
        "Allow Live updates",
        "settings.live_updates.allow",
        Lucide.ExternalLink,
        "Allow Live updates in Android settings so they appear on your lock screen and status bar",
        onClick = { allowLiveUpdates(context) },
        tone = AppTheme.tones.warning,
    )
}

/** Opens Android's setting that lets the app's notifications show as Live updates. */
fun allowLiveUpdates(context: Context) { context.startSafely(
    Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_PROMOTION_SETTINGS)
        .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, context.packageName),
    "ui.settings",
) }
