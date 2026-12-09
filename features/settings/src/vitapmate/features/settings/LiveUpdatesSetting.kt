package vitapmate.features.settings

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.CalendarClock
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.GraduationCap
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MapPin
import kotlinx.coroutines.launch
import vitapmate.core.CustomRow
import vitapmate.core.LiveUpdateKind
import vitapmate.core.SettingChange
import vitapmate.core.SettingsPage
import vitapmate.data.Settings
import vitapmate.observability.logAction
import vitapmate.platform.Platform
import vitapmate.ui.AppTheme
import vitapmate.ui.GroupItem
import vitapmate.ui.GroupSegment
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberOnResume

@Composable
fun LiveUpdatesSetting() {
    if (!Platform.actions.capabilities.liveUpdates) return
    SettingsRows(SettingsPage.LIVE_UPDATES) {
        when (it) {
            CustomRow.LIVE_UPDATE_KINDS -> LiveUpdateKinds()
            CustomRow.ALLOW_LIVE_UPDATES -> AllowLiveUpdates()
            else -> Unit
        }
    }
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

/** A small card per kind of Live update, unfolding from the Live updates switch while it is on. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun LiveUpdateKinds() {
    if (!Platform.actions.capabilities.liveUpdates) return
    val env = LocalSettingsEnv.current
    val scope = rememberCoroutineScope()
    val haptics = rememberHaptics()
    val s = Settings.current
    val motion = MaterialTheme.motionScheme
    AnimatedVisibility(
        s.liveUpdates,
        enter = expandVertically(motion.defaultSpatialSpec(), Alignment.Top) + fadeIn(motion.defaultEffectsSpec()),
        exit = shrinkVertically(motion.fastSpatialSpec(), Alignment.Top) + fadeOut(motion.fastEffectsSpec()),
        label = "live.kinds",
    ) {
        GroupSegment(Modifier.testTag("settings.live_updates.kinds")) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (kind in LiveUpdateKind.entries) {
                    val on = s.liveUpdateEnabled(kind)
                    KindCard(kind, on, Modifier.weight(1f)) {
                        Settings.set(SettingChange.LiveUpdate(kind, !on))
                        haptics.toggle(!on)
                        scope.logAction("settings.live_updates.kind", "ui.settings", "live ${kind.name.lowercase()} ${if (on) "off" else "on"}")
                        scope.launch { env.refreshLiveUpdates("live.settings") }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun KindCard(kind: LiveUpdateKind, on: Boolean, modifier: Modifier, onToggle: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val accent = AppTheme.tones.accentTone
    val motion = MaterialTheme.motionScheme
    val fill by animateColorAsState(if (on) accent.subtle else scheme.surfaceContainerHighest, motion.fastEffectsSpec(), label = "live.kind.fill")
    val ink by animateColorAsState(if (on) accent.onSubtle else scheme.onSurfaceVariant, motion.fastEffectsSpec(), label = "live.kind.ink")
    val badge by animateColorAsState(if (on) accent.base else scheme.surfaceContainerLow, motion.fastEffectsSpec(), label = "live.kind.badge")
    val corner by animateDpAsState(if (on) 22.dp else 12.dp, motion.fastSpatialSpec(), label = "live.kind.corner")
    Surface(
        checked = on,
        onCheckedChange = { onToggle() },
        modifier = modifier.heightIn(min = 76.dp).testTag("settings.live_updates.${kind.name.lowercase()}"),
        shape = RoundedCornerShape(corner),
        color = fill,
        contentColor = ink,
    ) {
        Column(
            Modifier.padding(horizontal = 8.dp, vertical = 10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
        ) {
            Box(Modifier.size(32.dp).background(badge, CircleShape), Alignment.Center) {
                Icon(kind.icon, null, Modifier.size(16.dp), tint = if (on) scheme.onPrimary else scheme.onSurfaceVariant)
            }
            Text(kind.label(), style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

private val LiveUpdateKind.icon: ImageVector
    get() = when (this) {
        LiveUpdateKind.TIMETABLE -> Lucide.CalendarClock
        LiveUpdateKind.EXAMS -> Lucide.GraduationCap
        LiveUpdateKind.OUTINGS -> Lucide.MapPin
    }
