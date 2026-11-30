package vitapmate

import android.content.Context
import android.content.Intent
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import vitapmate.core.CustomRow
import vitapmate.core.SettingsPage
import vitapmate.data.Foreground
import vitapmate.data.Settings
import vitapmate.ui.AppTheme

/** Onboarding's Live updates group (Rust's rows; nothing before Android 16). */
@Composable
fun LiveUpdatesSetting() = SettingsRows(SettingsPage.LIVE_UPDATES) { if (it == CustomRow.ALLOW_LIVE_UPDATES) AllowLiveUpdates() }

/** Under the Live updates switch while Android doesn't promote the app's notifications: opens that system setting. */
@Composable
fun AllowLiveUpdates() {
    val context = LocalContext.current
    // Read again on return from the system setting.
    val promotable = remember(Foreground.resumes) { LiveUpdates.promotable(context) }
    if (!promotable) GroupItem(
        "Allow Live updates",
        "settings.live_updates.allow",
        Lucide.ExternalLink,
        "Android shows them as plain notifications until you allow it",
        onClick = { allowLiveUpdates(context) },
        tone = AppTheme.tones.warning,
    )
}

/** Live updates on, but Android doesn't promote them yet (the "Allow Live updates" row). */
fun liveUpdatesBlocked(context: Context): Boolean = LiveUpdates.supported() && Settings.liveUpdates && !LiveUpdates.promotable(context)

/** Opens Android's setting that lets the app's notifications show as Live updates. */
fun allowLiveUpdates(context: Context) = context.startActivity(
    Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_PROMOTION_SETTINGS)
        .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, context.packageName),
)
