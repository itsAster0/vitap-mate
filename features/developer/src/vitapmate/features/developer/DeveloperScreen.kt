package vitapmate.features.developer

import vitapmate.ui.copyText
import android.content.Intent
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Bug
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Server
import com.composables.icons.lucide.Share2
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.SquareActivity
import com.composables.icons.lucide.Unplug
import kotlinx.coroutines.Dispatchers
import vitapmate.data.offMain
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.CacheScope
import vitapmate.core.Core
import vitapmate.core.CustomRow
import vitapmate.core.DevAction
import vitapmate.core.DevOutcome
import vitapmate.core.ServerDevice
import vitapmate.core.SettingAction
import vitapmate.core.SettingChange
import vitapmate.core.SettingRow
import vitapmate.core.SwitchKey
import vitapmate.core.tunables
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.OtpPrompt
import vitapmate.data.SemesterChoice
import vitapmate.data.Settings
import vitapmate.data.accountVersion
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.AppTheme
import vitapmate.ui.DEVELOPER
import vitapmate.ui.GroupItem
import vitapmate.ui.INSPECTOR
import vitapmate.ui.ItemSwitch
import vitapmate.ui.LocalNav
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.ServerCalls
import vitapmate.ui.ServerConfirm
import vitapmate.ui.ServerLoad
import vitapmate.ui.SettingsGroup
import vitapmate.ui.StatusChip
import vitapmate.ui.TextDialog
import vitapmate.ui.Tile
import vitapmate.ui.ToastTone
import vitapmate.ui.after
import vitapmate.ui.ago
import vitapmate.ui.groups
import vitapmate.ui.neutralTone
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberServerActions
import vitapmate.ui.showToast

/** Platform services the app shell supplies to [DeveloperScreen]. */
class DeveloperHost(
    val rows: List<SettingRow>,
    val onSwitch: (SwitchKey, Boolean) -> Unit,
    val onSyncNow: () -> Unit,
    val onTestNotification: suspend () -> Unit,
    val onPreviewLiveUpdates: suspend () -> Unit,
    val onPreviewUpdate: (UpdatePreviewKind) -> Unit,
)

/**
 * Settings → Developer, the Flutter app's Debug page: logs and the Inspector, the session, refresh
 * times, saved data and mail forwarding, as Rust's rows. Actions are flows `dev.*` (log src
 * `ui.dev`); clearing never signs out: the saved account signs in again on the next fetch.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun DeveloperScreen(host: DeveloperHost) {
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var editServer by remember { mutableStateOf(false) }
    var setAccount by remember { mutableStateOf(false) }
    var previewUpdate by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    var serverRead by remember { mutableIntStateOf(0) }
    val server by produceState<String?>(null, serverRead) { value = dev("dev.server") { c, f -> c.devForwardingServer(f) } }
    val rows = host.rows
    val onSwitch = host.onSwitch

    /** Runs [work] in flow [name]; [done] is the toast. A failure is logged and toasted. */
    fun act(name: String, done: (String) -> Pair<String, String>?, work: suspend (Core, String) -> String) = scope.launch {
        dev(name, work)?.let { result -> done(result)?.let { (title, text) -> showToast(title, text) } }
            ?: showToast("Action failed", "See flow $name in the Inspector.", tone = ToastTone.Error)
    }

    fun turnOff() {
        Settings.set(SettingChange.DeveloperEnabled(false))
        haptics.toggle(false)
        nav.pop()
    }

    val onAction: (SettingAction) -> Unit = { action ->
        when (action) {
            SettingAction.STATE_DUMP -> {
                context.sendBroadcast(Intent("vitapmate.DUMP").setPackage(context.packageName))
                showToast("State dumped", "files/state.json")
            }
            SettingAction.SET_ACCOUNT -> setAccount = true
            SettingAction.COPY_COOKIES -> scope.launch {
                val json = dev("dev.copy_cookies") { c, f -> (c.devAction(f, DevAction.CookieEditorJson) as? DevOutcome.Text)?.value.orEmpty() }
                when {
                    json == null -> showToast("Action failed", "See flow dev.copy_cookies in the Inspector.", tone = ToastTone.Error)
                    json.isEmpty() -> showToast("No saved cookies", "Refresh a page once and try again.")
                    else -> {
                        if (context.copyText("VTOP cookies", json)) showToast("Copied", "Cookie-Editor JSON is on the clipboard.")
                    }
                }
            }
            SettingAction.CLEAR_SESSION -> scope.launch {
                if (OtpPrompt.pending) OtpPrompt.cancel()
                dev("dev.clear_session") { c, f -> c.devAction(f, DevAction.ClearSession) }?.let {
                    // The web view's cookies are the same session's.
                    offMain("ui.dev", "web view cookies") {
                        android.webkit.CookieManager.getInstance().apply {
                            removeAllCookies(null)
                            flush()
                        }
                    }
                    showToast("Session cleared", "The next fetch signs in again.")
                } ?: showToast("Action failed", "See flow dev.clear_session in the Inspector.", tone = ToastTone.Error)
            }
            SettingAction.SYNC_NOW -> {
                host.onSyncNow()
                showToast("Background sync started", "Go to the home screen; a notification shows if anything changed.")
            }
            SettingAction.TEST_NOTIFICATION -> scope.launch { offMain("ui.dev", "test notification") { host.onTestNotification() } }
            SettingAction.PREVIEW_LIVE_UPDATES -> scope.launch { offMain("ui.dev", "live preview") { host.onPreviewLiveUpdates() } }
            SettingAction.PREVIEW_UPDATE -> previewUpdate = true
            SettingAction.RESET_TIMES -> scope.launch {
                withContext(Dispatchers.IO) {
                    tunables().forEach { Settings.apply(SettingChange.Tunable(it.key, null)) }
                }
                Log.info("ui.dev", "tunables reset")
                showToast("Defaults restored", "Timeout and session settings apply on next launch.")
            }
            SettingAction.CLEAR_SEMESTER -> scope.launch { clearCache(CacheScope.SEMESTER, "This semester's pages fetch again.") }
            SettingAction.CLEAR_ALL -> scope.launch { clearCache(CacheScope.ALL, "Pages fetch again when they open.") }
            SettingAction.RESET_SEMESTER -> scope.launch {
                dev("dev.reset_semester") { c, f -> c.devAction(f, DevAction.ResetSemester).also { SemesterChoice.readCache(f) } }?.let {
                    showToast("Semester reset", "Choose the semester to show.")
                } ?: showToast("Action failed", "See flow dev.reset_semester in the Inspector.", tone = ToastTone.Error)
            }
            SettingAction.DROP_HISTORY ->
                act("dev.drop_history", { "History trimmed" to "Dropped the latest entry from $it courses." }) { c, f ->
                    "${(c.devAction(f, DevAction.DropLatestHistory) as? DevOutcome.Count)?.value ?: 0u}"
                }
            SettingAction.CLEAR_ATTENDANCE ->
                act("dev.clear_attendance", { if (it == "true") "Attendance cleared" to "Refresh to bring it back." else "No attendance saved" to "Nothing to clear." }) { c, f ->
                    "${(c.devAction(f, DevAction.ClearAttendance) as? DevOutcome.Flag)?.value == true}"
                }
            SettingAction.SIMULATE_CHANGES ->
                act("dev.simulate_changes", { n -> "Rolled back $n pages" to "Refresh all (More) or a background run now records them in Changes." }) { c, f ->
                    "${(c.devAction(f, DevAction.SimulateChanges) as? DevOutcome.Count)?.value ?: 0u}"
                }
        }
    }
    val custom: @Composable (CustomRow) -> Unit = { id ->
        when (id) {
            // As on Android: on from tapping the version 7 times, off here (and Developer leaves Settings).
            CustomRow.DEVELOPER_OPTIONS -> {
                val warning = AppTheme.tones.warning
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).clip(MaterialTheme.shapes.extraLarge).background(warning.subtle)
                        .clickable { turnOff() }.testTag("dev.enabled").padding(horizontal = 16.dp, vertical = 14.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(40.dp).background(warning.base, RoundedCornerShape(14.dp)), Alignment.Center) {
                        Icon(Lucide.Bug, null, Modifier.size(20.dp), tint = warning.subtle)
                    }
                    Text("Developer options", Modifier.weight(1f), style = MaterialTheme.typography.titleMediumEmphasized, color = warning.onSubtle)
                    ItemSwitch(true, { if (!it) turnOff() })
                }
            }
            CustomRow.DEVELOPER_TILES -> Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                Tile("Inspector", "dev.inspector", Lucide.SquareActivity, MaterialShapes.Cookie9Sided.toShape(), "Flows with their Kotlin and Rust lines", true, Modifier.weight(1f), onClick = { nav.push(Route.Screen(INSPECTOR)) })
                Tile("Share logs", "dev.share_logs", Lucide.Share2, CircleShape, "The log file, through the share sheet", false, Modifier.weight(1f), onClick = { scope.launch { shareLogs(context) } })
            }
            CustomRow.SERVER -> GroupItem("Server", "dev.forwarding_server", Lucide.Server, server ?: "…", onClick = { editServer = true })
            CustomRow.SERVER_DEVICE -> ServerDeviceRows()
            // Settings' own.
            else -> Unit
        }
    }

    val groups = remember(rows) { rows.groups() }
    Page("Developer", DEVELOPER) { padding ->
        LazyColumn(contentPadding = padding) {
            items(groups) { SettingsGroup(it, custom, onSwitch, onAction) }
        }
    }

    if (previewUpdate) UpdatePreviewDialog(host.onPreviewUpdate) { previewUpdate = false }
    if (setAccount) CredentialsDialog({ setAccount = false }) { username, password ->
        scope.launch {
            dev("dev.set_account") { c, f -> c.devAction(f, DevAction.SetAccount(username, password)) }?.let {
                accountVersion++
                haptics.confirm()
                showToast("Credentials set", "Not checked with VTOP.")
            } ?: showToast("Action failed", "See flow dev.set_account in the Inspector.", tone = ToastTone.Error)
        }
    }
    if (editServer) {
        TextDialog(
            "Server",
            "Every server call goes here: Convex, e.g. http://127.0.0.1:3210 with adb reverse. A forwarding address made on another server stops working here.",
            server.orEmpty(),
            number = false,
            check = { it.trim().startsWith("http://") || it.trim().startsWith("https://") },
            onDismiss = { editServer = false },
            onDefault = { act("dev.server", { serverRead++; "Default server" to "New setups use the default." }) { c, f -> c.devAction(f, DevAction.SetForwardingServer(null)).let { "" } } },
        ) { url ->
            act("dev.server", { serverRead++; "Server set" to url.trim() }) { c, f -> c.devAction(f, DevAction.SetForwardingServer(url)).let { "" } }
        }
    }
}

/** Clears cached pages: running fetches stop (they'd save again) and open pages read nothing, so they fetch. */
private suspend fun clearCache(scope: CacheScope, done: String) {
    AppScope.launch { attempt { coreFlow("fetch.cancel") { core, f -> core.cancelFetches(f) } } }
    dev("dev.clear_cache") { c, f -> c.devAction(f, DevAction.ClearCache(scope)).also { Log.info("ui.dev", "cache cleared", f, mapOf("scope" to scope.name)) } }
        ?.let { showToast("Cache cleared", done) }
        ?: showToast("Action failed", "See flow dev.clear_cache in the Inspector.", tone = ToastTone.Error)
}

/** [work] on the core in flow [name], off the main thread; null when it failed (logged, never its data). */
private suspend fun <T : Any> dev(name: String, work: suspend (Core, String) -> T): T? = attempt {
    flow(name) { f -> withContext(Dispatchers.IO) { work(AppCore.await(), f) } }
}.getOrElse { e ->
    Log.warn("ui.dev", "$name failed: ${e::class.simpleName}")
    null
}

/** Developer's server calls, as flows `dev.<name>`. */
private val devServerCall = ServerCalls("dev", "Developer")

/**
 * This phone on the server (Rust's `server_device`, which never proves): its id, when it was
 * registered, whether the server holds its push token, and Remove (asks first). A removed phone
 * registers again the next time it talks to the server.
 */
@Composable
private fun ServerDeviceRows() {
    val scope = rememberCoroutineScope()
    val actions = rememberServerActions(devServerCall)
    var phase by remember { mutableStateOf<ServerLoad<ServerDevice>>(ServerLoad.Loading) }
    fun load() {
        scope.launch { phase = phase.after(devServerCall("server_device") { c, f -> c.serverDevice(f) }) }
    }
    LaunchedEffect(Unit) { load() }
    when (val p = phase) {
        ServerLoad.Loading -> GroupItem("This phone on the server", "dev.server_device", Lucide.Smartphone, "…")
        is ServerLoad.Failed -> GroupItem("This phone on the server", "dev.server_device", Lucide.Smartphone, p.problem.message, onClick = { phase = ServerLoad.Loading; load() })
        is ServerLoad.Ready -> when (val d = p.value) {
            is ServerDevice.Unregistered -> GroupItem(d.label, "dev.server_device", Lucide.Smartphone, "Not registered: no identity on the server yet")
            is ServerDevice.Registered -> {
                GroupItem(
                    d.label,
                    "dev.server_device",
                    Lucide.Smartphone,
                    listOfNotNull("Id ${d.id}…", d.registeredAt?.let { "registered ${ago(it)}" }).joinToString(" · "),
                    below = {
                        Row(Modifier.padding(top = 4.dp)) {
                            if (d.pushToken) StatusChip("Push token set", AppTheme.tones.success) else StatusChip("No push token", neutralTone)
                        }
                    },
                )
                GroupItem(
                    "Remove this phone from the server",
                    "dev.server_device.remove",
                    Lucide.Unplug,
                    "Its keys and push token; it registers again later",
                    enabled = !actions.busy,
                    tone = AppTheme.tones.danger,
                    onClick = {
                        actions.ask(
                            ServerConfirm(
                                "Remove this phone from the server?",
                                "The server deletes this phone's keys and push token, unlinks it from your account and takes it off the forwarding address (deleting the address if it's the only phone on it). Your account and its other phones stay. The phone registers again the next time it talks to the server.",
                                "Remove",
                                "remove_device",
                                "This phone is removed from the server.",
                            ) { c, f -> c.deleteServerDevice(f) },
                        )
                    },
                )
            }
        }
    }
    actions.Dialog { load() }
}
