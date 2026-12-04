package vitapmate.features.settings

import vitapmate.data.offMain
import vitapmate.data.AppStore
import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.foundation.background
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import kotlinx.coroutines.launch
import vitapmate.core.ChangeKind
import vitapmate.core.SettingChange
import vitapmate.core.SyncHealth
import vitapmate.core.syncHourChoices
import vitapmate.data.Settings
import vitapmate.data.coreFlow
import vitapmate.observability.logAction
import vitapmate.ui.AppTheme
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.GroupItem
import vitapmate.ui.GroupSegment
import vitapmate.ui.ItemSwitch
import vitapmate.ui.ListGroup
import vitapmate.ui.MailForwarding

/** Why background sync is paused, while it is on (also in Settings' "Needs you"); null otherwise. */
fun syncPaused(syncAvailable: Boolean): String? = AppStore.view.syncPaused?.takeIf { Settings.current.backgroundSync && syncAvailable }

private fun syncSummary(available: Boolean, on: Boolean, paused: String?): String = when {
    !available -> "Set up OTP auto-fill first"
    paused != null -> "Paused: $paused"
    on -> "Checks VTOP every ${Settings.current.syncHours} h and tells you what changed"
    else -> "Check VTOP while the app is closed and tell you what changed"
}

/**
 * "Check for changes" (background sync) as one status card: the switch row, then [details] (how
 * the last run went, when the next is due) given whether it is on; the accent tone when on, warning
 * when paused, neutral when off. Until OTP auto-fill works (nobody can type the code in the
 * background) the switch is greyed and a button opens the OTP auto-fill sheet. Turning it on asks
 * for the notification permission (Android 13+).
 */
@Composable
fun BackgroundSyncSetting(details: @Composable ColumnScope.(on: Boolean) -> Unit) {
    val context = LocalContext.current
    val env = LocalSettingsEnv.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { MailForwarding.load("settings") }
    var otpSheet by rememberSaveable { mutableStateOf(false) }
    val available = env.syncAvailable()
    val s = Settings.current
    val on = s.backgroundSync && available
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scope.logAction("settings.notifications", "ui.settings", "notification permission", mapOf("granted" to "$granted"))
    }
    val set = { value: Boolean ->
        Settings.set(SettingChange.BackgroundSync(value))
        if (value) scope.launch { offMain("ui.settings", "sync health") { coreFlow("sync.health") { c, f -> c.setSyncHealth(f, SyncHealth.Active(0u)) } } }
        scope.launch { offMain("ui.settings", "background sync schedule") { env.applySync(context) } }
        if (value && Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS)
        scope.logAction("settings.background_sync", "ui.settings", "background sync ${if (value) "on" else "off"}", mapOf("hours" to "${Settings.current.syncHours}"))
    }
    val paused = AppStore.view.syncPaused?.takeIf { on }
    val tones = AppTheme.tones
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).clip(MaterialTheme.shapes.extraLarge)
            .background(if (paused != null) tones.warning.subtle else if (on) tones.accentTone.subtle else MaterialTheme.colorScheme.surfaceContainerHigh)
            .padding(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 16.dp),
    ) {
        GroupItem(
            "Check for changes",
            "sync.toggle",
            Lucide.RefreshCw,
            syncSummary(available, on, paused),
            enabled = available,
            onClick = { set(!on) },
            trailing = { ItemSwitch(on, { set(it) }, enabled = available) },
            on = on,
            tone = if (paused != null) AppTheme.tones.warning else null,
        )
        if (!available) {
            FilledTonalButton({ otpSheet = true }, Modifier.align(Alignment.End).testTag("sync.set_up_otp")) { Text("Set up") }
        }
        details(on)
    }
    if (otpSheet) env.otpAutofillSheet { otpSheet = false }
}

/**
 * Under "Check for changes": how often it checks and which changes it tells about; greyed, with
 * a note, while it is off.
 */
@Composable
fun SyncOptions() {
    val context = LocalContext.current
    val env = LocalSettingsEnv.current
    val scope = rememberCoroutineScope()
    val s = Settings.current
    val on = s.backgroundSync && env.syncAvailable()
    val label = @Composable { text: String, top: Boolean ->
        Text(text, Modifier.padding(top = if (top) 0.dp else 8.dp), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    ListGroup(null, footer = if (on) null else "Turn on Check for changes to get these") {
        GroupSegment(Modifier.testTag("settings.sync_options")) {
            Column(Modifier.alpha(if (on) 1f else 0.5f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                label("How often", true)
                val choices = remember { syncHourChoices() }
                ConnectedChoice(
                    choices.map { it.hours },
                    s.syncHours,
                    { h ->
                        if (!on) return@ConnectedChoice
                        Settings.set(SettingChange.SyncHours(h))
                        scope.launch { offMain("ui.settings", "background sync schedule") { env.applySync(context) } }
                        scope.logAction("settings.sync_hours", "ui.settings", "sync every $h h", mapOf("hours" to "$h"))
                    },
                    tag = "settings.sync_hours",
                    key = { "$it" },
                    label = { h -> choices.first { it.hours == h }.label },
                )
                label("Tell me about", false)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (kind in ChangeKind.entries) {
                        val active = kind !in s.notifyOff
                        val name = kind.name.lowercase()
                        FilterChip(
                            active,
                            { Settings.set(SettingChange.Notifies(kind, !active)) },
                            { Text(name.replaceFirstChar { it.uppercase() }, style = MaterialTheme.typography.labelLarge) },
                            Modifier.testTag("settings.notify.$name"),
                            enabled = on,
                            leadingIcon = if (active) {
                                { Icon(Lucide.Check, null, Modifier.size(16.dp)) }
                            } else null,
                        )
                    }
                }
            }
        }
    }
}
