package vitapmate.features.settings

import android.Manifest
import vitapmate.data.AppStore
import vitapmate.data.demo
import vitapmate.data.rejected
import android.content.pm.ApplicationInfo
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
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
import com.composables.icons.lucide.LogOut
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Network
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.Utensils
import kotlinx.coroutines.launch
import vitapmate.core.Core
import vitapmate.core.CustomRow
import vitapmate.core.Route as VtopRoute
import vitapmate.core.SettingRow
import vitapmate.core.SettingsHost
import vitapmate.core.SettingsPage
import vitapmate.core.SwitchKey
import vitapmate.core.settingsRows
import vitapmate.data.Downloads
import vitapmate.data.SemesterChoice
import vitapmate.data.Settings
import vitapmate.data.accountVersion
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.data.signOut
import vitapmate.observability.logAction
import vitapmate.ui.ACCOUNT
import vitapmate.ui.AppDialog
import vitapmate.ui.AppTheme
import vitapmate.ui.CONNECTION
import vitapmate.ui.Chevron
import vitapmate.ui.DownloadFolderDialog
import vitapmate.ui.GroupItem
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalUser
import vitapmate.ui.MailForwarding
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.SETTINGS
import vitapmate.ui.SettingsGroup
import vitapmate.ui.StatusChip
import vitapmate.ui.groups
import vitapmate.ui.neutralTone
import vitapmate.ui.rememberOnResume
import vitapmate.ui.shortSemesterName
import vitapmate.ui.title

/** Last cached profile summary per user so Settings renders its header on frame 1 without popping in. */
private var lastSettingsProfile: Pair<String?, Triple<String, String, String>>? = null

/** Last read chosen route so the Connection row renders its chip on frame 1. */
private var lastChosenRoute: VtopRoute? = null

/**
 * The Settings hub: the profile, what needs the student, then a row per settings page (Rust's
 * [SettingsPage.MAIN]) with a summary of it.
 */
@Composable
fun SettingsScreen() {
    val nav = LocalNav.current
    val currentUser = LocalUser.current
    val user by produceState(currentUser, accountVersion) {
        value = orNull { coreFlow("settings.user", Core::signedInUser) }
    }
    // The name, VTOP's photo and the registration number from the cached profile, when the Profile page has fetched it.
    val initialProfile = remember(currentUser) { lastSettingsProfile?.takeIf { it.first == currentUser }?.second }
    val profile by produceState(initialProfile, currentUser) {
        val loaded = orNull { coreFlow("settings.profile", Core::cachedProfile) }
            ?.let { p -> p.name.ifBlank { null }?.let { Triple(it, p.photo, p.registrationNumber) } }
        if (loaded != null) {
            lastSettingsProfile = currentUser to loaded
            value = loaded
        }
    }
    // OTP auto-fill's state, for its warning and the hub's summaries.
    LaunchedEffect(Unit) { MailForwarding.load("settings") }
    val context = LocalContext.current
    val env = LocalSettingsEnv.current
    var otpSheet by rememberSaveable { mutableStateOf(false) }
    val dndAccess by rememberOnResume(true) { env.classModeGranted(context) }
    val promotable by rememberOnResume(true) { env.liveUpdatesPromotable(context) }
    val s = Settings.current
    // What already shows as a warning on a row, repeated at the top; each does what its row does.
    val needs = buildList {
        if (AppStore.view.account.rejected) add(Need("Your account", "VTOP rejected the saved password", "account") { nav.push(Route.Screen(ACCOUNT)) })
        syncPaused(env.syncAvailable())?.let { add(Need("Check for changes", "Paused: $it", "sync") { nav.push(Route.Settings(SettingsPage.NOTIFICATIONS)) }) }
        if (!AppStore.view.account.demo) otpWarning()?.let { add(Need("OTP auto-fill", it, "otp") { otpSheet = true }) }
        if (env.classModeSupported() && s.classMode && !dndAccess) add(Need("Allow Do Not Disturb access", "Nothing is silenced until you allow vitapmate", "class_mode") { env.allowClassMode(context) })
        if (env.liveUpdatesSupported() && s.liveUpdates && !promotable) add(Need("Allow Live updates", "Android shows them as plain notifications until you allow it", "live_updates") { allowLiveUpdates(context) })
    }
    val rows = rememberSettingsRows(SettingsPage.MAIN)
    val groups = remember(rows) { rows.groups() }

    Page("Settings", SETTINGS) { padding ->
        LazyColumn(contentPadding = padding) {
            item { ProfileHeader(user ?: LocalUser.current, profile?.first, profile?.second, profile?.third) }
            if (needs.isNotEmpty()) item { NeedsYou(needs) }
            items(groups) { SettingsGroup(it, { id -> SettingsCustomRow(id) }) }
        }
    }

    if (otpSheet) env.otpAutofillSheet { otpSheet = false }
}

/** One of the hub's pages ([page]), titled as its hub row is. */
@Composable
fun SettingsPageScreen(page: SettingsPage) {
    val title = rememberSettingsRows(SettingsPage.MAIN).firstNotNullOfOrNull { (it as? SettingRow.Page)?.takeIf { row -> row.page == page }?.item?.label }
    val rows = rememberSettingsRows(page)
    val groups = remember(rows) { rows.groups() }
    val onSwitch = rememberSwitchEffects()
    Page(title ?: "Settings", "settings.${page.name.lowercase()}") { padding ->
        LazyColumn(contentPadding = padding) {
            items(groups) { SettingsGroup(it, { id -> SettingsCustomRow(id) }, onSwitch) }
        }
    }
}

/** A row or group Rust leaves to the platform, with any sheet or dialog it opens. */
@Composable
private fun SettingsCustomRow(id: CustomRow) {
    val nav = LocalNav.current
    val env = LocalSettingsEnv.current
    when (id) {
        CustomRow.SEMESTER -> SemesterSetting()
        CustomRow.OTP_AUTOFILL -> OtpAutofillSetting()
        CustomRow.BACKGROUND_SYNC -> {
            BackgroundSyncSetting {}
            SyncOptions()
        }
        CustomRow.CONNECTION -> ConnectionRow()
        CustomRow.ATTENDANCE_GUIDE -> GroupItem(
            "How the numbers work",
            "settings.attendance_guide",
            Lucide.BookOpen,
            "What each number means and when it can be off",
            onClick = { nav.push(Route.Detail("attendance", "guide", "How the numbers work")) },
            trailing = { Chevron() },
        )
        CustomRow.ALLOW_LIVE_UPDATES -> AllowLiveUpdates()
        CustomRow.CLASS_MODE, CustomRow.ASSISTANT, CustomRow.CALENDAR -> env.extraCustomRow(id)
        CustomRow.APPEARANCE -> AppearanceGroup()
        CustomRow.DOWNLOAD_FOLDER -> {
            var open by remember { mutableStateOf(false) }
            GroupItem("Download folder", "settings.download_folder", Lucide.FolderDown, Downloads.label(), onClick = { open = true }, trailing = { Chevron() })
            if (open) DownloadFolderDialog({ open = false })
        }
        CustomRow.MESS_TIMINGS -> {
            var open by remember { mutableStateOf(false) }
            GroupItem("Mess timings", "settings.mess_timings", Lucide.Utensils, env.messTimingsSummary(), onClick = { open = true }, trailing = { Chevron() })
            if (open) env.messTimingsSheet { open = false }
        }
        CustomRow.SIGN_OUT -> SignOutButton()
        // Developer's own.
        else -> Unit
    }
}

/** How the app reaches VTOP: the chosen route in a chip; opens Connection. */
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
        "Choose a faster or lighter way when your network is slow",
        onClick = { nav.push(Route.Screen(CONNECTION)) },
        trailing = { Chevron() },
        below = route?.let { { StatusChip(it.title(), neutralTone, Modifier.padding(top = 6.dp)) } },
    )
}

/** A problem in "Needs you": a row's [title] and warning [text]; [onClick] does what tapping that row does. */
private class Need(val title: String, val text: String, val tag: String, val onClick: () -> Unit)

/** Live problems from the rows below, in the warning tone, under the profile header. */
@Composable
private fun NeedsYou(needs: List<Need>) {
    val warning = AppTheme.tones.warning
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).clip(MaterialTheme.shapes.extraLarge).background(warning.subtle)
            .padding(top = 14.dp, bottom = 6.dp).testTag("settings.needs_you"),
    ) {
        Text("Needs you · ${needs.size}", Modifier.padding(horizontal = 18.dp), style = MaterialTheme.typography.labelLarge, color = warning.base)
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

/** Account & semester's last item: sign out, in the danger tone, asked first. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun SignOutButton() {
    val danger = AppTheme.tones.danger
    var confirm by remember { mutableStateOf(false) }
    Button(
        { confirm = true },
        Modifier.fillMaxWidth().padding(start = 18.dp, top = 26.dp, end = 18.dp, bottom = 12.dp).height(58.dp).testTag("settings.sign_out"),
        shape = CircleShape,
        colors = ButtonDefaults.buttonColors(containerColor = danger.subtle, contentColor = danger.onSubtle),
    ) {
        Icon(Lucide.LogOut, null, Modifier.size(20.dp), tint = danger.base)
        Spacer(Modifier.width(10.dp))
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
        ) { Text("The saved account and cached pages are removed from this phone.") }
    }
}

/** Rust's rows for [page], again whenever a setting or what the phone can do changes. */
@Composable
fun rememberSettingsRows(page: SettingsPage): List<SettingRow> {
    val context = LocalContext.current
    val env = LocalSettingsEnv.current
    val dndAccess by rememberOnResume(true) { env.classModeSupported() && env.classModeGranted(context) }
    val livePromoted by rememberOnResume(true) { env.liveUpdatesPromotable(context) }
    val semesters = SemesterChoice.semesters
    val host = SettingsHost(
        demo = AppStore.view.account.demo,
        rejected = AppStore.view.account.rejected,
        liveUpdates = env.liveUpdatesSupported(),
        classMode = env.classModeSupported(),
        assistant = Build.VERSION.SDK_INT >= 36,
        httpEngine = Build.VERSION.SDK_INT >= 34,
        debuggable = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0,
        otpReady = env.syncAvailable(),
        otpWarning = if (AppStore.view.account.demo) null else otpWarning(),
        dndAccess = dndAccess,
        livePromoted = livePromoted,
        semester = semesters?.items?.firstOrNull { it.id == semesters.selected }?.let(::shortSemesterName),
    )
    val settings = Settings.current
    return remember(page, settings, host) { settingsRows(page, settings, host) }
}

/**
 * What the phone does after a switch is saved: calculated insights redraw the widgets and live
 * surfaces; Live updates asks for the notification permission when turned on.
 */
@Composable
fun rememberSwitchEffects(): (SwitchKey, Boolean) -> Unit {
    val context = LocalContext.current
    val env = LocalSettingsEnv.current
    val scope = rememberCoroutineScope()
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scope.logAction("settings.notifications", "ui.settings", "notification permission", mapOf("granted" to "$granted"))
        scope.launch { env.refreshLiveUpdates(context, "live.settings") }
    }
    return { key, on ->
        when (key) {
            SwitchKey.CALCULATED_INSIGHTS, SwitchKey.SHOW_SKIP_ADVICE -> scope.launch { env.onInsightsChanged(context) }
            SwitchKey.LIVE_UPDATES -> if (on) ask.launch(Manifest.permission.POST_NOTIFICATIONS) else scope.launch { env.refreshLiveUpdates(context, "live.settings") }
            else -> Unit
        }
    }
}

/** [page]'s groups outside a lazy list (onboarding). */
@Composable
fun SettingsRows(page: SettingsPage, custom: @Composable (CustomRow) -> Unit = {}) {
    val onSwitch = rememberSwitchEffects()
    rememberSettingsRows(page).groups().forEach { SettingsGroup(it, custom, onSwitch) }
}

/** Onboarding's Insights group: Calculated insights and Classes you can skip, each asked first. */
@Composable
fun InsightsSetting() = SettingsRows(SettingsPage.INSIGHTS)
