package vitapmate.features.settings

import androidx.compose.runtime.*
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import vitapmate.core.CustomRow
import vitapmate.core.SettingsPage
import vitapmate.platform.Platform
import vitapmate.ui.AppTheme
import vitapmate.ui.GroupItem
import vitapmate.ui.rememberOnResume

@Composable
fun LiveUpdatesSetting() {
    if (!Platform.actions.capabilities.liveUpdates) return
    SettingsRows(SettingsPage.LIVE_UPDATES) { if (it == CustomRow.ALLOW_LIVE_UPDATES) AllowLiveUpdates() }
}

@Composable
fun AllowLiveUpdates() {
    if (!Platform.actions.capabilities.liveUpdates) return
    val env = LocalSettingsEnv.current
    val openLiveUpdates = rememberOpenLiveUpdatesSettings()
    val promotable by rememberOnResume(true) { env.liveUpdatesPromotable() }
    if (!promotable) GroupItem(
        "Allow Live updates",
        "settings.live_updates.allow",
        Lucide.ExternalLink,
        "Allow Live updates in Android settings so they appear on your lock screen and status bar",
        onClick = openLiveUpdates,
        tone = AppTheme.tones.warning,
    )
}
