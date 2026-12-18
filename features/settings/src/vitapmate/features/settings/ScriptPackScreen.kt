package vitapmate.features.settings

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Layers
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Package
import com.composables.icons.lucide.PackageCheck
import com.composables.icons.lucide.Pin
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.RotateCcw
import com.composables.icons.lucide.ShieldAlert
import com.composables.icons.lucide.ShieldCheck
import com.composables.icons.lucide.TriangleAlert
import kotlinx.coroutines.launch
import vitapmate.core.Core
import vitapmate.core.PackChannel
import vitapmate.core.PackErrorSummary
import vitapmate.core.PackHealthKind
import vitapmate.core.PackSlotKind
import vitapmate.core.PackSlotSummary
import vitapmate.core.ScriptPackDetails
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.ui.ActionButton
import vitapmate.ui.AppDialog
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.Callout
import vitapmate.ui.ChoiceChip
import vitapmate.ui.GroupItem
import vitapmate.ui.GroupSegment
import vitapmate.ui.ListGroup
import vitapmate.ui.Page
import vitapmate.ui.SectionCard
import vitapmate.ui.SkeletonList
import vitapmate.ui.Space
import vitapmate.ui.StatusChip
import vitapmate.ui.ToastTone
import vitapmate.ui.Tone
import vitapmate.ui.ToneBadge
import vitapmate.ui.rememberCopy
import vitapmate.ui.showToast
import vitapmate.ui.system.ActionPhase

/** Route of the Script packs screen, pushed from Advanced settings. */
const val SCRIPT_PACKS = "script_packs"

/** Last read pack details so the Advanced row and this screen render on frame 1. */
internal var lastPackDetails: ScriptPackDetails? = null

/** The one pack call in flight; the others wait for it. */
private enum class PackAction { CHANNEL, SYNC, QUARANTINE, SAFE_MODE, SWITCH_SLOT }

internal fun PackChannel.packLabel(): String = when (this) {
    PackChannel.STABLE -> "Stable"
    PackChannel.PREVIEW -> "Preview"
    PackChannel.DEV -> "Dev"
}

private fun PackSlotKind.packLabel(): String = when (this) {
    PackSlotKind.EMBEDDED -> "Embedded"
    PackSlotKind.SLOT_A -> "Slot A"
    PackSlotKind.SLOT_B -> "Slot B"
    PackSlotKind.DEV_OVERRIDE -> "Dev override"
}

private fun healthLabel(d: ScriptPackDetails): String = when {
    d.safeMode || d.health == PackHealthKind.SAFE_MODE -> "Safe mode"
    d.health == PackHealthKind.CONFIRMED -> "Confirmed"
    d.health == PackHealthKind.ROLLED_BACK -> "Rolled back"
    else -> "Pending · ${d.pendingAttempts} ${if (d.pendingAttempts == 1u) "boot" else "boots"}"
}

/** One line for the Advanced row, e.g. "Preview · v2 · Confirmed". */
internal fun packSummary(d: ScriptPackDetails): String = when {
    d.safeMode -> "Safe mode"
    else -> "${d.activeChannel.packLabel()} · v${d.activeVersion} · ${d.activeSlot.packLabel()}"
}

private fun shortHash(hash: String): String = if (hash.length <= 16) hash else "${hash.take(8)}…${hash.takeLast(6)}"

@Composable
private fun healthTone(d: ScriptPackDetails): Tone {
    val tones = AppTheme.tones
    return when {
        d.safeMode || d.health == PackHealthKind.SAFE_MODE || d.health == PackHealthKind.ROLLED_BACK -> tones.danger
        d.health == PackHealthKind.CONFIRMED -> tones.success
        else -> tones.warning
    }
}

@Composable
fun ScriptPackScreen() {
    val scope = rememberCoroutineScope()
    var details by remember { mutableStateOf(lastPackDetails) }
    var failed by remember { mutableStateOf(false) }
    var reads by remember { mutableIntStateOf(0) }
    var busy by remember { mutableStateOf<PackAction?>(null) }
    var confirmSafeMode by remember { mutableStateOf(false) }

    LaunchedEffect(reads) {
        failed = false
        attempt { coreFlow("settings.packs") { c, f -> c.scriptPackDetails(f) } }
            .onSuccess {
                lastPackDetails = it
                details = it
            }
            .onFailure { failed = true }
    }

    fun perform(action: PackAction, flow: String, done: (ScriptPackDetails, ScriptPackDetails?) -> Unit, call: suspend (Core, String) -> ScriptPackDetails) {
        if (busy != null) return
        busy = action
        val before = details
        scope.launch {
            attempt { coreFlow(flow, call) }
                .onSuccess {
                    lastPackDetails = it
                    details = it
                    done(it, before)
                }
                .onFailure { showToast("Couldn't update script packs", "Try again in a moment.", tone = ToastTone.Error) }
            busy = null
        }
    }

    Page("Script packs", SCRIPT_PACKS) { padding ->
        LazyColumn(contentPadding = padding) {
            val d = details
            if (d == null) {
                item("state") {
                    if (failed) {
                        Callout(
                            Lucide.TriangleAlert,
                            AppTheme.tones.warning,
                            "Couldn't read the script pack status.",
                            Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        ) {
                            Button({ reads++ }, Modifier.padding(top = Space.sm), variant = ButtonVariant.Tonal, prefix = Lucide.RefreshCw) { Text("Try again") }
                        }
                    } else {
                        SkeletonList(Modifier.padding(horizontal = 16.dp), count = 3)
                    }
                }
                return@LazyColumn
            }
            item("hero") { ActivePackCard(d) }
            item("channel") {
                ChannelCard(d, busy == PackAction.CHANNEL, enabled = busy == null) { channel ->
                    perform(PackAction.CHANNEL, "settings.packs.channel", { after, _ ->
                        val note = if (after.activeChannel == channel) "Running v${after.activeVersion}" else "It installs on the next check"
                        showToast("Switched to ${channel.packLabel()}", note, tone = ToastTone.Success)
                    }) { c, f -> c.setScriptPackChannel(f, channel) }
                }
            }
            item("slots") {
                SlotsGroup(d.slots, d.allowedChannels, d.safeMode, busy == PackAction.SWITCH_SLOT, enabled = busy == null) { slot ->
                    perform(PackAction.SWITCH_SLOT, "settings.packs.switch_slot", { after, _ ->
                        showToast(
                            "Switched to ${after.activeSlot.packLabel()}",
                            "${after.activeChannel.packLabel()} · v${after.activeVersion}",
                            tone = ToastTone.Success,
                        )
                    }) { c, f -> c.switchScriptPackSlot(f, slot) }
                }
            }
            if (d.quarantinedEntries.isNotEmpty()) {
                item("quarantine") {
                    QuarantineGroup(d.quarantinedEntries, busy == PackAction.QUARANTINE, enabled = busy == null) {
                        perform(PackAction.QUARANTINE, "settings.packs.quarantine", { _, _ ->
                            showToast("Quarantine cleared", "Those scripts run again from the installed pack.", tone = ToastTone.Success)
                        }) { c, f -> c.clearScriptQuarantine(f) }
                    }
                }
            }
            item("history") { HistoryGroup(d) }
            item("actions") {
                ActionsGroup(
                    d,
                    busy,
                    onSync = {
                        perform(PackAction.SYNC, "settings.packs.sync", { after, prior ->
                            val newest = after.slots.filter { it.occupied }.maxOfOrNull { it.version } ?: after.activeVersion
                            val known = prior?.slots?.filter { it.occupied }?.maxOfOrNull { it.version } ?: prior?.activeVersion
                            if (known != null && newest > known) {
                                showToast("Pack update downloaded", "v$newest is ready.", tone = ToastTone.Success)
                            } else {
                                showToast("Script pack is up to date", "${after.activeChannel.packLabel()} · v${after.activeVersion}")
                            }
                        }) { c, f -> c.syncScriptPackNow(f) }
                    },
                    onExitSafeMode = {
                        perform(PackAction.SAFE_MODE, "settings.packs.safe_mode", { _, _ ->
                            showToast("Safe mode off", "Scripts run from the installed pack again.", tone = ToastTone.Success)
                        }) { c, f -> c.exitScriptSafeMode(f) }
                    },
                    onEnterSafeMode = { confirmSafeMode = true },
                )
            }
        }
    }

    if (confirmSafeMode) {
        AppDialog(
            { confirmSafeMode = false },
            "Enter safe mode?",
            "Enter safe mode",
            {
                confirmSafeMode = false
                perform(PackAction.SAFE_MODE, "settings.packs.safe_mode", { _, _ ->
                    showToast("Safe mode on", "Scripts run from the built-in baseline pack.", tone = ToastTone.Warning)
                }) { c, f ->
                    c.setScriptSafeMode(true)
                    c.scriptPackDetails(f)
                }
            },
            icon = Lucide.ShieldAlert,
            danger = true,
            confirmTag = "script_packs.safe_mode.confirm",
        ) { Text("Scripts will run from the baseline pack built into the app until you exit safe mode. Downloaded packs stay on this phone.") }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ActivePackCard(d: ScriptPackDetails) {
    SectionCard(Modifier.padding(horizontal = 16.dp, vertical = 8.dp).testTag("script_packs.active")) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
            StatusChip(d.activeChannel.packLabel(), AppTheme.tones.accentTone, icon = Lucide.Layers)
            Text("v${d.activeVersion}", style = MaterialTheme.typography.titleLargeEmphasized)
            Spacer(Modifier.weight(1f))
            ToneBadge(healthLabel(d), tone = healthTone(d))
        }
        FlowRow(
            Modifier.padding(top = Space.md),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            ToneBadge(d.activeSlot.packLabel(), icon = Lucide.Package)
            if (d.slots.any { it.active && it.isFactory }) ToneBadge("Factory")
            ToneBadge("API v${d.activeApi} · Engine v${d.engineVersion}")
            d.pinnedSha256?.let { ToneBadge("Pinned ${shortHash(it)}", tone = AppTheme.tones.accentTone, icon = Lucide.Pin) }
        }
        HorizontalDivider(Modifier.padding(vertical = Space.md), color = MaterialTheme.colorScheme.outlineVariant)
        HashRow("Archive SHA-256", d.activeSha256, "script_packs.archive_sha")
        HashRow("Content SHA-256", d.activeContentSha256, "script_packs.content_sha")
        HashRow("Install hash", d.installHash, "script_packs.install_hash") {
            if (d.installHash != null) {
                if (d.installHashLinked) {
                    StatusChip("Linked to account", AppTheme.tones.success)
                } else {
                    StatusChip("Anonymous (not linked)", AppTheme.tones.warning)
                }
            }
        }
    }
}

@Composable
private fun HashRow(label: String, value: String?, tag: String, chip: (@Composable () -> Unit)? = null) {
    val copy = rememberCopy()
    val full = value?.takeIf { it.isNotEmpty() }
    Row(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium)
            .then(if (full != null) Modifier.clickable { copy(full) } else Modifier)
            .testTag(tag).padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(Space.md),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Row(horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalAlignment = Alignment.CenterVertically) {
                Text(label, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                chip?.invoke()
            }
            Text(
                full?.let(::shortHash) ?: "Not created yet",
                style = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                color = if (full != null) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (full != null) Icon(Lucide.Copy, "Copy $label", Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ChannelCard(d: ScriptPackDetails, switching: Boolean, enabled: Boolean, onPick: (PackChannel) -> Unit) {
    SectionCard(
        Modifier.padding(horizontal = 16.dp, vertical = 8.dp).testTag("script_packs.channel"),
        title = "Channel",
        subtitle = "Stable is tested for everyone. Preview and Dev get new scripts first.",
        action = if (switching) {
            { LoadingIndicator(Modifier.size(24.dp).testTag("script_packs.channel.loading")) }
        } else {
            null
        },
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
            PackChannel.entries.forEach { channel ->
                val allowed = channel in d.allowedChannels
                ChoiceChip(
                    selected = channel == d.selectedChannel,
                    onClick = { if (channel != d.selectedChannel) onPick(channel) },
                    label = channel.packLabel(),
                    modifier = Modifier.testTag("script_packs.channel.${channel.name.lowercase()}"),
                    icon = if (allowed) null else Lucide.Lock,
                    enabled = allowed && enabled,
                )
            }
        }
        val access = if (d.allowedChannels.all { it == PackChannel.STABLE }) {
            "Stable only — request preview access from the developer"
        } else {
            "Your account has access to: ${PackChannel.entries.filter { it in d.allowedChannels }.joinToString { it.packLabel() }}"
        }
        Text(access, Modifier.padding(top = Space.sm), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        if (d.selectedChannel != d.activeChannel) {
            Text(
                "${d.selectedChannel.packLabel()} is selected; ${d.activeChannel.packLabel()} runs until it installs.",
                Modifier.padding(top = Space.xs),
                style = MaterialTheme.typography.bodySmall,
                color = AppTheme.tones.warning.base,
            )
        }
    }
}

@Composable
private fun SlotsGroup(
    slots: List<PackSlotSummary>,
    allowedChannels: List<PackChannel>,
    safeMode: Boolean,
    switching: Boolean,
    enabled: Boolean,
    onSwitch: (PackSlotKind) -> Unit,
) {
    val copy = rememberCopy()
    val tones = AppTheme.tones
    ListGroup(
        "A/B slots",
        footer = "A new pack installs into the idle slot and becomes active after a healthy start. Tap a slot to copy its hash, or use an installed slot directly.",
    ) {
        slots.forEach { slot ->
            val name = slot.slot.packLabel()
            val detail = if (slot.occupied) {
                "${slot.channel.packLabel()} · v${slot.version} · ${shortHash(slot.sha256)}"
            } else {
                "Empty"
            }
            val switchable = slot.occupied &&
                (!slot.active || safeMode) &&
                (slot.slot == PackSlotKind.SLOT_A || slot.slot == PackSlotKind.SLOT_B) &&
                (slot.isFactory || slot.channel in allowedChannels)
            GroupItem(
                name,
                "script_packs.slot.${slot.slot.name.lowercase()}",
                if (slot.active) Lucide.PackageCheck else Lucide.Package,
                detail,
                enabled = slot.occupied,
                onClick = if (slot.occupied && slot.sha256.isNotEmpty()) {
                    { copy(slot.sha256) }
                } else {
                    null
                },
                on = slot.active,
                trailing = if (switchable) {
                    {
                        Button(
                            onPress = if (enabled) ({ onSwitch(slot.slot) }) else null,
                            modifier = Modifier.testTag("script_packs.slot.${slot.slot.name.lowercase()}.use"),
                            variant = ButtonVariant.Tonal,
                        ) { Text(if (switching) "…" else "Use") }
                    }
                } else {
                    null
                },
                below = if (slot.active || slot.confirmedFallback || slot.isFactory) {
                    {
                        Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            if (slot.active) ToneBadge("Active", tone = tones.accentTone)
                            if (slot.confirmedFallback) ToneBadge("Confirmed fallback", tone = tones.success)
                            if (slot.isFactory) ToneBadge("Factory")
                        }
                    }
                } else {
                    null
                },
            )
        }
    }
}

@Composable
private fun QuarantineGroup(entries: List<String>, clearing: Boolean, enabled: Boolean, onClear: () -> Unit) {
    val warning = AppTheme.tones.warning
    ListGroup("Quarantined scripts", titleEnd = "${entries.size}", footer = "These scripts failed repeatedly, so the app uses the baseline version instead.") {
        entries.forEach { entry ->
            GroupItem(entry, "script_packs.quarantine.$entry", Lucide.ShieldAlert, "Using baseline fallback", tone = warning)
        }
        GroupSegment {
            ActionButton(
                if (clearing) ActionPhase.Busy else ActionPhase.Idle,
                if (enabled) onClear else null,
                "Clear quarantine & retry",
                Modifier.fillMaxWidth().testTag("script_packs.quarantine.clear"),
                busyLabel = "Clearing…",
                icon = Lucide.RotateCcw,
            )
        }
    }
}

@Composable
private fun HistoryGroup(d: ScriptPackDetails) {
    val tones = AppTheme.tones
    val rollback = d.lastRollback
    if (rollback == null && d.recentErrors.isEmpty()) {
        ListGroup("Health") {
            GroupItem("No rollbacks or script errors", "script_packs.healthy", Lucide.CircleCheck, tone = tones.success)
        }
        return
    }
    rollback?.let {
        Callout(
            Lucide.RotateCcw,
            tones.danger,
            it.reason,
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp).testTag("script_packs.rollback"),
            title = "Rolled back from v${it.fromVersion} (${shortHash(it.fromSha256)})",
        )
    }
    if (d.recentErrors.isNotEmpty()) {
        ListGroup("Recent script errors", titleEnd = "${d.recentErrors.size}") {
            d.recentErrors.forEachIndexed { i, error -> ErrorItem(error, i) }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ErrorItem(error: PackErrorSummary, index: Int) {
    val tones = AppTheme.tones
    GroupSegment(Modifier.testTag("script_packs.error.$index")) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
            Text(error.entry, Modifier.weight(1f), style = MaterialTheme.typography.titleSmallEmphasized, maxLines = 2, overflow = TextOverflow.Ellipsis)
            ToneBadge("×${error.count}", tone = tones.danger)
        }
        FlowRow(
            Modifier.padding(vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            ToneBadge(error.phase)
            ToneBadge(error.errorKind, tone = tones.warning)
            if (error.quarantined) ToneBadge("Quarantined", tone = tones.danger, icon = Lucide.ShieldAlert)
        }
        Text(
            error.message,
            style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ActionsGroup(d: ScriptPackDetails, busy: PackAction?, onSync: () -> Unit, onExitSafeMode: () -> Unit, onEnterSafeMode: () -> Unit) {
    val idle = busy == null
    ListGroup(
        "Actions",
        footer = if (d.safeMode) {
            "Safe mode runs the baseline pack built into the app and skips downloaded packs."
        } else {
            "Safe mode resets scripts to the baseline pack built into the app."
        },
    ) {
        GroupSegment {
            ActionButton(
                if (busy == PackAction.SYNC) ActionPhase.Busy else ActionPhase.Idle,
                if (idle) onSync else null,
                "Check for pack update",
                Modifier.fillMaxWidth().testTag("script_packs.sync"),
                busyLabel = "Checking…",
                icon = Lucide.RefreshCw,
            )
            Spacer(Modifier.height(Space.sm))
            if (d.safeMode) {
                ActionButton(
                    if (busy == PackAction.SAFE_MODE) ActionPhase.Busy else ActionPhase.Idle,
                    if (idle) onExitSafeMode else null,
                    "Exit safe mode",
                    Modifier.fillMaxWidth().testTag("script_packs.safe_mode.exit"),
                    busyLabel = "Exiting…",
                    icon = Lucide.ShieldCheck,
                )
            } else {
                Button(
                    if (idle) onEnterSafeMode else null,
                    Modifier.fillMaxWidth().testTag("script_packs.safe_mode.enter"),
                    variant = ButtonVariant.Outline,
                    prefix = Lucide.ShieldAlert,
                ) {
                    Text(if (busy == PackAction.SAFE_MODE) "Entering safe mode…" else "Enter safe mode", style = MaterialTheme.typography.labelLarge)
                }
            }
        }
    }
}
