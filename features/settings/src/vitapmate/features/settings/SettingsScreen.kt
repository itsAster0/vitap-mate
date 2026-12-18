package vitapmate.features.settings

import vitapmate.data.AppStore
import vitapmate.data.demo
import vitapmate.data.rejected
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.BookOpen
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.FolderDown
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.LogOut
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MessageSquare
import com.composables.icons.lucide.Network
import com.composables.icons.lucide.Package
import com.composables.icons.lucide.Server
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.Utensils
import kotlinx.coroutines.launch
import vitapmate.core.Core
import vitapmate.core.CustomRow
import vitapmate.core.DevAction
import vitapmate.core.Route as VtopRoute
import vitapmate.core.SettingRow
import vitapmate.core.SettingsHost
import vitapmate.core.SettingsPage
import vitapmate.core.SwitchKey
import vitapmate.core.VitianStatus
import vitapmate.core.settingsRows
import vitapmate.data.Downloads
import vitapmate.data.SemesterChoice
import vitapmate.data.Settings
import vitapmate.data.accountVersion
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.data.signOut
import vitapmate.observability.logAction
import vitapmate.platform.Platform
import vitapmate.ui.ACCOUNT
import vitapmate.ui.AppDialog
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.CONNECTION
import vitapmate.ui.Chevron
import vitapmate.ui.DownloadFolderDialog
import vitapmate.ui.FEEDBACK
import vitapmate.ui.GroupItem
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalUser
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.TextDialog
import vitapmate.ui.ToastTone
import vitapmate.ui.showToast
import vitapmate.ui.SETTINGS
import vitapmate.ui.SettingsGroup
import vitapmate.ui.StatusChip
import vitapmate.ui.UPDATES
import vitapmate.ui.VITIAN_BACKUP
import vitapmate.ui.groups
import vitapmate.ui.neutralTone
import vitapmate.ui.rememberFeedbackUnread
import vitapmate.ui.rememberOnResume
import vitapmate.ui.shortSemesterName
import vitapmate.ui.title

/** Last cached profile summary per user so Settings renders its header on frame 1 without popping in. */
private var lastSettingsProfile: Pair<String?, Triple<String, String, String>>? = null

/** Last read chosen route so the Connection row renders its chip on frame 1. */
private var lastChosenRoute: VtopRoute? = null

@Composable
fun SettingsScreen() {
    val nav = LocalNav.current
    val currentUser = LocalUser.current
    val user by produceState(currentUser, accountVersion) {
        value = orNull { coreFlow("settings.user", Core::signedInUser) }
    }
    val initialProfile = remember(currentUser) { lastSettingsProfile?.takeIf { it.first == currentUser }?.second }
    val profile by produceState(initialProfile, currentUser) {
        val loaded = orNull { coreFlow("settings.profile", Core::cachedProfile) }
            ?.let { p -> p.name.ifBlank { null }?.let { Triple(it, p.photo, p.registrationNumber) } }
        if (loaded != null) {
            lastSettingsProfile = currentUser to loaded
            value = loaded
        }
    }
    val env = LocalSettingsEnv.current
    val caps = Platform.actions.capabilities
    val openLiveUpdates = rememberOpenLiveUpdatesSettings()
    var otpSheet by rememberSaveable { mutableStateOf(false) }
    val dndAccess by rememberOnResume(true) { env.classModeGranted() }
    val promotable by rememberOnResume(true) { env.liveUpdatesPromotable() }
    val s = Settings.current
    val needs = buildList {
        if (AppStore.view.account.rejected) add(Need("Your account", "VTOP rejected the saved password", "account") { nav.push(Route.Screen(ACCOUNT)) })
        if (caps.backgroundSync) syncPaused(env.syncAvailable())?.let { add(Need("Check for changes", "Paused: $it", "sync") { nav.push(Route.Settings(SettingsPage.NOTIFICATIONS)) }) }
        if (!AppStore.view.account.demo) otpWarning()?.let { add(Need("OTP auto-fill", it, "otp") { otpSheet = true }) }
        if (AppStore.view.features.vitianBackup && AppStore.view.vitian.available && !AppStore.view.account.demo && AppStore.view.vitian.status is VitianStatus.Expired) {
            add(Need("VITian backup", "Backup session expired — tap to renew", "vitian") { nav.push(Route.Screen(VITIAN_BACKUP)) })
        }
        if (caps.classMode && env.classModeSupported() && s.classMode && !dndAccess) add(Need("Allow Do Not Disturb access", "Allow Vitap Mate so it can silence your phone during classes", "class_mode") { env.allowClassMode() })
        if (caps.liveUpdates && env.liveUpdatesSupported() && s.liveUpdates && !promotable) add(Need("Allow Live updates", "Allow Live updates in Android settings so they appear on your lock screen and status bar", "live_updates") { openLiveUpdates() })
    }
    val rows = rememberSettingsRows(SettingsPage.MAIN)
    val groups = remember(rows) { rows.groups() }
    val onSwitch = rememberSwitchEffects()

    Page("Settings", SETTINGS) { padding ->
        LazyColumn(contentPadding = padding) {
            item { ProfileHeader(user ?: LocalUser.current, profile?.first, profile?.second, profile?.third) }
            if (needs.isNotEmpty()) item { NeedsYou(needs) }
            items(groups) { SettingsGroup(it, { id -> SettingsCustomRow(id) }, onSwitch) }
        }
    }

    if (otpSheet) env.otpAutofillSheet { otpSheet = false }
}

@Composable
fun SettingsPageScreen(page: SettingsPage) {
    val title = rememberSettingsRows(SettingsPage.MAIN).firstNotNullOfOrNull { (it as? SettingRow.Page)?.takeIf { row -> row.page == page }?.item?.label }
    val rows = rememberSettingsRows(page)
    val groups = remember(rows) { rows.groups() }
    val onSwitch = rememberSwitchEffects()
    Page(title ?: "Settings", "settings.${page.name.lowercase()}") { padding ->
        LazyColumn(contentPadding = padding) {
            items(groups) { SettingsGroup(it, { id -> SettingsCustomRow(id, page) }, onSwitch) }
        }
    }
}

@Composable
private fun SettingsCustomRow(id: CustomRow, page: SettingsPage = SettingsPage.MAIN) {
    val nav = LocalNav.current
    val env = LocalSettingsEnv.current
    val caps = Platform.actions.capabilities
    when (id) {
        CustomRow.SEMESTER -> SemesterSetting()
        CustomRow.OTP_AUTOFILL -> OtpAutofillSetting()
        CustomRow.VITIAN_BACKUP -> VitianBackupSetting { nav.push(Route.Screen(VITIAN_BACKUP)) }
        CustomRow.BACKGROUND_SYNC -> if (caps.backgroundSync) {
            BackgroundSyncSetting {}
            SyncOptions()
        }
        CustomRow.CONNECTION -> ConnectionRow()
        CustomRow.SERVER -> {
            ServerRow()
            // Shares Server's slot: Advanced's rows come from Rust and have no Script packs row of their own.
            if (page == SettingsPage.ADVANCED) ScriptPacksRow()
        }
        CustomRow.ATTENDANCE_GUIDE -> GroupItem(
            "How the numbers work",
            "settings.attendance_guide",
            Lucide.BookOpen,
            "What each number means and when it can be off",
            onClick = { nav.push(Route.Detail("attendance", "guide", "How the numbers work")) },
            trailing = { Chevron() },
        )
        CustomRow.ALLOW_LIVE_UPDATES -> if (caps.liveUpdates) AllowLiveUpdates()
        CustomRow.LIVE_UPDATE_KINDS -> if (caps.liveUpdates) LiveUpdateKinds()
        CustomRow.CLASS_MODE -> if (caps.classMode) env.extraCustomRow(id)
        CustomRow.ASSISTANT -> if (caps.assistant) env.extraCustomRow(id)
        CustomRow.CALENDAR -> if (caps.calendarSync) env.extraCustomRow(id)
        CustomRow.APPEARANCE -> AppearanceGroup()
        CustomRow.DOWNLOAD_FOLDER -> if (caps.downloadFolderPicker) {
            var open by remember { mutableStateOf(false) }
            GroupItem("Download folder", "settings.download_folder", Lucide.FolderDown, Downloads.label(), onClick = { open = true }, trailing = { Chevron() })
            if (open) DownloadFolderDialog({ open = false })
        }
        CustomRow.MESS_TIMINGS -> {
            var open by remember { mutableStateOf(false) }
            GroupItem("Mess timings", "settings.mess_timings", Lucide.Utensils, env.messTimingsSummary(), onClick = { open = true }, trailing = { Chevron() })
            if (open) env.messTimingsSheet { open = false }
        }
        CustomRow.FEEDBACK -> FeedbackRow()
        CustomRow.ABOUT -> AboutRow()
        CustomRow.SIGN_OUT -> SignOutButton()
        else -> Unit
    }
}

@Composable
private fun ConnectionRow() {
    val nav = LocalNav.current
    val route by produceState(lastChosenRoute) {
        val loaded = orNull { coreFlow("settings.route") { c, f -> c.routeStatus(f) } }
        if (loaded != null) {
            lastChosenRoute = loaded.chosen
            value = loaded.chosen
        }
    }
    GroupItem(
        "How the app reaches VTOP",
        "settings.connection",
        Lucide.Network,
        "Use Data saver to shrink VTOP pages on slow or limited networks",
        onClick = { nav.push(Route.Screen(CONNECTION)) },
        trailing = { Chevron() },
        below = route?.let { chosen ->
            {
                Row(Modifier.padding(top = 6.dp)) { StatusChip(chosen.title(), neutralTone) }
            }
        },
    )
}

@Composable
private fun ScriptPacksRow() {
    val nav = LocalNav.current
    val details by produceState(lastPackDetails) {
        orNull { coreFlow("settings.packs") { c, f -> c.scriptPackDetails(f) } }?.let {
            lastPackDetails = it
            value = it
        }
    }
    GroupItem(
        "Script packs",
        "settings.script_packs",
        Lucide.Package,
        details?.let(::packSummary) ?: "…",
        onClick = { nav.push(Route.Screen(SCRIPT_PACKS)) },
        trailing = { Chevron() },
    )
}

@Composable
private fun FeedbackRow() {
    val nav = LocalNav.current
    val unread = rememberFeedbackUnread()
    GroupItem(
        "Feedback",
        "settings.feedback",
        Lucide.MessageSquare,
        if (unread > 0) "You have a new reply" else "Report a bug or suggest an idea",
        onClick = { nav.push(Route.Screen(FEEDBACK)) },
        trailing = {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                if (unread > 0) StatusChip("$unread new", AppTheme.tones.accentTone)
                Chevron()
            }
        },
    )
}

@Composable
private fun AboutRow() {
    val nav = LocalNav.current
    val version = LocalSettingsEnv.current.appVersion()
    GroupItem(
        "About",
        "settings.about",
        Lucide.Info,
        version?.let { "Version $it · What's new and credits" } ?: "What's new and credits",
        onClick = { nav.push(Route.Screen(UPDATES)) },
        trailing = { Chevron() },
    )
}

private class Need(val title: String, val text: String, val tag: String, val onClick: () -> Unit)

@Composable
private fun NeedsYou(needs: List<Need>) {
    val warning = AppTheme.tones.warning
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).clip(MaterialTheme.shapes.extraLarge).background(warning.subtle)
            .padding(top = 14.dp, bottom = 6.dp).testTag("settings.needs_you"),
    ) {
        Text("Needs attention · ${needs.size}", Modifier.padding(horizontal = 18.dp), style = MaterialTheme.typography.labelLarge, color = warning.base)
        needs.forEach { need ->
            Row(
                Modifier.fillMaxWidth().clickable(onClick = need.onClick).testTag("settings.needs_you.${need.tag}").padding(horizontal = 18.dp, vertical = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Lucide.TriangleAlert, null, Modifier.size(20.dp), tint = warning.base)
                Column(Modifier.weight(1f)) {
                    Text(need.title, style = MaterialTheme.typography.titleSmall, color = warning.onSubtle)
                    Text(need.text, style = MaterialTheme.typography.bodyMedium, color = warning.onSubtle)
                }
                Icon(Lucide.ChevronRight, null, Modifier.size(20.dp), tint = warning.onSubtle)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun SignOutButton() {
    var confirm by remember { mutableStateOf(false) }
    Button(
        { confirm = true },
        Modifier.fillMaxWidth().padding(start = 18.dp, top = 26.dp, end = 18.dp, bottom = 12.dp).height(58.dp).testTag("settings.sign_out"),
        variant = ButtonVariant.Danger,
        prefix = Lucide.LogOut,
    ) {
        Text("Sign out", style = MaterialTheme.typography.titleSmallEmphasized)
    }
    if (confirm) {
        AppDialog(
            { confirm = false },
            "Sign out?",
            "Sign out",
            {
                confirm = false
                signOut()
            },
            icon = Lucide.LogOut,
            danger = true,
            confirmTag = "settings.sign_out.confirm",
        ) { Text("Your saved login and offline data will be removed from this phone.") }
    }
}

@Composable
fun rememberSettingsRows(page: SettingsPage): List<SettingRow> {
    val env = LocalSettingsEnv.current
    val caps = Platform.actions.capabilities
    val debuggable = isDebugBuild()
    val dndAccess by rememberOnResume(true) { caps.classMode && env.classModeSupported() && env.classModeGranted() }
    val livePromoted by rememberOnResume(true) { caps.liveUpdates && env.liveUpdatesPromotable() }
    val semesters = SemesterChoice.semesters
    val features = AppStore.view.features
    val host = SettingsHost(
        demo = AppStore.view.account.demo,
        rejected = AppStore.view.account.rejected,
        liveUpdates = caps.liveUpdates && env.liveUpdatesSupported(),
        classMode = caps.classMode && env.classModeSupported(),
        assistant = caps.assistant && isAssistantSupported(),
        httpEngine = caps.httpEngineToggle,
        debuggable = debuggable,
        otpReady = env.syncAvailable(),
        otpWarning = if (AppStore.view.account.demo) null else otpWarning(),
        dndAccess = dndAccess,
        livePromoted = livePromoted,
        semester = semesters?.items?.firstOrNull { it.id == semesters.selected }?.let(::shortSemesterName),
        vitianAvailable = features.vitianBackup && AppStore.view.vitian.available,
        connectedApps = features.serverConfigured,
        proxy = features.proxy,
    )
    val settings = Settings.current
    return remember(page, settings, host) { settingsRows(page, settings, host) }
}

@Composable
fun rememberSwitchEffects(): (SwitchKey, Boolean) -> Unit {
    val env = LocalSettingsEnv.current
    val scope = rememberCoroutineScope()
    val ask = rememberNotificationPermissionRequester { granted ->
        scope.logAction("settings.notifications", "ui.settings", "notification permission", mapOf("granted" to "$granted"))
        scope.launch { env.refreshLiveUpdates("live.settings") }
    }
    return { key, on ->
        when (key) {
            SwitchKey.CALCULATED_INSIGHTS, SwitchKey.SHOW_SKIP_ADVICE -> scope.launch { env.onInsightsChanged() }
            SwitchKey.LIVE_UPDATES -> if (on) ask() else scope.launch { env.refreshLiveUpdates("live.settings") }
            else -> Unit
        }
    }
}

@Composable
fun SettingsRows(page: SettingsPage, custom: @Composable (CustomRow) -> Unit = {}) {
    val onSwitch = rememberSwitchEffects()
    rememberSettingsRows(page).groups().forEach { SettingsGroup(it, custom, onSwitch) }
}

@Composable
fun InsightsSetting() = SettingsRows(SettingsPage.INSIGHTS)

@Composable
private fun ServerRow() {
    val scope = rememberCoroutineScope()
    val debuggable = isDebugBuild()
    var edit by remember { mutableStateOf(false) }
    var serverRead by remember { mutableIntStateOf(0) }
    val server by produceState<String?>(null, serverRead) {
        value = orNull { coreFlow("settings.server") { c, f -> c.devForwardingServer(f) } }
    }
    val detail = when (val current = server) {
        null -> "…"
        "" -> "Not set (local only)"
        else -> current
    }
    GroupItem("Server", "settings.server", Lucide.Server, detail, onClick = { edit = true }, trailing = { Chevron() })
    if (edit) {
        val hint = if (debuggable) {
            "Convex server URL (https://..., or http://... in debug builds). Leave empty or tap Default to reset."
        } else {
            "Convex server URL (https://...). Leave empty or tap Default to reset."
        }
        TextDialog(
            "Server",
            hint,
            server.orEmpty(),
            number = false,
            check = { raw ->
                val trimmed = raw.trim()
                trimmed.isEmpty() || trimmed.startsWith("https://") || (debuggable && trimmed.startsWith("http://"))
            },
            onDismiss = { edit = false },
            onDefault = {
                scope.launch {
                    attempt { coreFlow("settings.server") { c, f -> c.devAction(f, DevAction.SetForwardingServer(null)) } }
                        .onSuccess {
                            serverRead++
                            showToast("Server reset", "Using the build default.")
                        }
                        .onFailure { showToast("Couldn't reset server", "Try again in a moment.", tone = ToastTone.Error) }
                }
            },
        ) { url ->
            val trimmed = url.trim().ifEmpty { null }
            scope.launch {
                attempt { coreFlow("settings.server") { c, f -> c.devAction(f, DevAction.SetForwardingServer(trimmed)) } }
                    .onSuccess {
                        serverRead++
                        showToast(if (trimmed == null) "Server cleared" else "Server set", trimmed ?: "Local-only mode.")
                    }
                    .onFailure { showToast("Invalid server URL", if (debuggable) "Use https:// or http://." else "Use an https:// URL.", tone = ToastTone.Error) }
            }
        }
    }
}
