package vitapmate

import android.Manifest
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
import vitapmate.core.SettingRow
import vitapmate.core.SettingsHost
import vitapmate.core.SettingsPage
import vitapmate.core.SwitchKey
import vitapmate.core.settingsRows
import vitapmate.data.AccountWatch
import vitapmate.data.Downloads
import vitapmate.data.Foreground
import vitapmate.data.Settings
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.features.attendance.ATTENDANCE_GUIDE
import vitapmate.features.docs.MessTimingsSheet
import vitapmate.features.docs.messTimingsSummary
import vitapmate.features.login.OtpAutofillSheet
import vitapmate.observability.logAction
import vitapmate.ui.AppDialog
import vitapmate.ui.AppTheme
import vitapmate.ui.DownloadFolderDialog
import vitapmate.ui.StatusChip
import vitapmate.ui.neutralTone

/** Last cached profile summary per user so Settings renders its header on frame 1 without popping in. */
private var lastSettingsProfile: Pair<String?, Triple<String, String, String>>? = null

/**
 * Account (with the semester), appearance (theme, colours, tabs), diagnostics and about. [jump] is
 * a group title to open scrolled to, as its chip would.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SettingsScreen(jump: String? = null) {
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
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
    // The chosen route, for the Connection row's chip (shared with ConnectionScreen so it opens without jumping).
    val route by produceState(lastRouteStatus?.chosen) {
        val loaded = orNull { coreFlow("settings.route") { c, f -> c.routeStatus(f) } }
        if (loaded != null) {
            lastRouteStatus = loaded
            value = loaded.chosen
        }
    }
    val context = LocalContext.current
    val list = rememberLazyListState()
    var otpSheet by rememberSaveable { mutableStateOf(false) }
    // What already shows as a warning on a row, repeated at the top; each does what its row does.
    val needs = buildList {
        if (AccountWatch.rejected) add(Need("Your account", "VTOP rejected the saved password", "account") { nav.push(Route.Screen(ACCOUNT)) })
        syncPaused()?.let { add(Need("Background sync", "Paused: $it", "sync") { nav.push(Route.Screen(SYNC_HISTORY)) }) }
        if (!AccountWatch.demo) otpWarning()?.let { add(Need("OTP auto-fill", it, "otp") { otpSheet = true }) }
        val resumes = Foreground.resumes
        if (remember(resumes) { ClassMode.blocked(context) }) add(Need("Allow Do Not Disturb access", "Nothing is silenced until you allow vitapmate", "class_mode") { ClassMode.allow(context) })
        if (remember(resumes) { liveUpdatesBlocked(context) }) add(Need("Allow Live updates", "Android shows them as plain notifications until you allow it", "live_updates") { allowLiveUpdates(context) })
    }
    val rows = rememberSettingsRows(SettingsPage.MAIN)
    val groups = remember(rows) { rows.groups() }
    val onSwitch = rememberSwitchEffects()
    // Each group's title and its item's index in the list below (the profile, "Needs you" and these chips come first).
    val jumps = groups.mapIndexedNotNull { i, group -> group.title?.let { it to 3 + i } }
    LaunchedEffect(jump) { jumps.firstOrNull { it.first == jump }?.let { list.scrollToItem(it.second) } }
    var confirmSignOut by remember { mutableStateOf(false) }
    var messTimings by remember { mutableStateOf(false) }
    var downloadFolder by remember { mutableStateOf(false) }
    val custom: @Composable (CustomRow) -> Unit = { id ->
        when (id) {
            CustomRow.SEMESTER -> SemesterSetting()
            CustomRow.OTP_AUTOFILL -> OtpAutofillSetting()
            CustomRow.BACKGROUND_SYNC -> BackgroundSyncRow { nav.push(Route.Screen(SYNC_HISTORY)) }
            CustomRow.CONNECTION -> GroupItem(
                "Connection",
                "settings.connection",
                Lucide.Network,
                "How the app reaches VTOP",
                onClick = { nav.push(Route.Screen(CONNECTION)) },
                trailing = { Chevron() },
                below = route?.let { { StatusChip(it.title(), neutralTone, Modifier.padding(top = 6.dp)) } },
            )
            CustomRow.ATTENDANCE_GUIDE -> GroupItem(
                "How the numbers work",
                "settings.attendance_guide",
                Lucide.BookOpen,
                "What each number means and when it can be off",
                onClick = { nav.push(Route.Detail("attendance", ATTENDANCE_GUIDE, "How the numbers work")) },
                trailing = { Chevron() },
            )
            CustomRow.ALLOW_LIVE_UPDATES -> AllowLiveUpdates()
            CustomRow.CLASS_MODE -> ClassModeSetting()
            CustomRow.ASSISTANT -> AssistantSetting()
            CustomRow.CALENDAR -> CalendarSync.Setting()
            CustomRow.APPEARANCE -> AppearanceGroup()
            CustomRow.DOWNLOAD_FOLDER ->
                GroupItem("Download folder", "settings.download_folder", Lucide.FolderDown, Downloads.label(), onClick = { downloadFolder = true }, trailing = { Chevron() })
            CustomRow.MESS_TIMINGS ->
                GroupItem("Mess timings", "settings.mess_timings", Lucide.Utensils, messTimingsSummary(), onClick = { messTimings = true }, trailing = { Chevron() })
            CustomRow.SIGN_OUT -> SignOutButton { confirmSignOut = true }
            // Developer's own.
            else -> Unit
        }
    }

    Page("Settings", SETTINGS) { padding ->
        LazyColumn(state = list, contentPadding = padding) {
            item { ProfileHeader(user ?: LocalUser.current, profile?.first, profile?.second, profile?.third) }
            // Always an item (empty when nothing is wrong), so the groups keep their indices for the chips.
            item { if (needs.isNotEmpty()) NeedsYou(needs) }
            item {
                LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(jumps) { (title, index) ->
                        SuggestionChip(
                            { scope.launch { list.animateScrollToItem(index) } },
                            { Text(title) },
                            Modifier.testTag("settings.jump.${title.lowercase().replace(' ', '_')}"),
                        )
                    }
                }
            }
            items(groups) { SettingsGroup(it, custom, onSwitch) }
        }
    }

    if (otpSheet) OtpAutofillSheet { otpSheet = false }
    if (messTimings) MessTimingsSheet { messTimings = false }
    if (downloadFolder) DownloadFolderDialog({ downloadFolder = false })

    if (confirmSignOut) {
        AppDialog(
            { confirmSignOut = false },
            "Sign out?",
            "Sign out",
            {
                confirmSignOut = false
                AccountTeardown.signOut(context)
            },
            icon = Lucide.LogOut,
            danger = true,
            confirmTag = "settings.sign_out.confirm",
        ) { Text("The saved account and cached pages are removed from this phone.") }
    }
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

/** Settings' last item: sign out, in the danger tone. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun SignOutButton(onClick: () -> Unit) {
    val danger = AppTheme.tones.danger
    Button(
        onClick,
        Modifier.fillMaxWidth().padding(start = 18.dp, top = 26.dp, end = 18.dp, bottom = 12.dp).height(58.dp).testTag("settings.sign_out"),
        shape = CircleShape,
        colors = ButtonDefaults.buttonColors(containerColor = danger.subtle, contentColor = danger.onSubtle),
    ) {
        Icon(Lucide.LogOut, null, Modifier.size(20.dp), tint = danger.base)
        Spacer(Modifier.width(10.dp))
        Text("Sign out", style = MaterialTheme.typography.titleSmallEmphasized)
    }
}

/** Rust's rows for [page], again whenever a setting or what the phone can do changes. */
@Composable
fun rememberSettingsRows(page: SettingsPage): List<SettingRow> {
    val context = LocalContext.current
    val host = SettingsHost(
        demo = AccountWatch.demo,
        rejected = AccountWatch.rejected,
        liveUpdates = LiveUpdates.supported(),
        classMode = ClassMode.supported(),
        assistant = Build.VERSION.SDK_INT >= 36,
        httpEngine = Build.VERSION.SDK_INT >= 34,
        debuggable = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0,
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
    val scope = rememberCoroutineScope()
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scope.logAction("settings.notifications", "ui.settings", "notification permission", mapOf("granted" to "$granted"))
        scope.launch { LiveUpdates.refresh(context, "live.settings"); LiveUpdates.outings(context, "live.settings") }
    }
    return { key, on ->
        when (key) {
            SwitchKey.CALCULATED_INSIGHTS, SwitchKey.SHOW_SKIP_ADVICE -> scope.launch {
                Widgets.refresh(context)
                LiveUpdates.refresh(context, "settings.insights")
                ClassMode.refresh(context, "classmode.insights")
                CalendarSync.sync(context, "calendar.insights")
            }
            SwitchKey.LIVE_UPDATES -> if (on) ask.launch(Manifest.permission.POST_NOTIFICATIONS) else scope.launch { LiveUpdates.refresh(context, "live.settings") }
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
