package vitapmate

import vitapmate.data.AppStore
import vitapmate.data.demo
import vitapmate.data.username
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.TriangleAlert
import kotlinx.coroutines.launch
import vitapmate.core.AppPhase
import vitapmate.core.ClientNotice
import vitapmate.core.InstallChannel
import vitapmate.core.PausedScope
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.InspectorOpener
import vitapmate.data.LocalInspector
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.features.developer.FlowScreen
import vitapmate.features.login.ChooseSemester
import vitapmate.features.login.FetchOtpOverlay
import vitapmate.features.login.OtpAutofillSheet
import vitapmate.features.login.InviteGateScreen
import vitapmate.features.login.LoginScreen
import vitapmate.features.settings.LocalSettingsEnv
import vitapmate.observability.Log
import vitapmate.platform.Platform
import vitapmate.ui.ACCOUNT
import vitapmate.ui.ClientNoticeSheet
import vitapmate.ui.DownloadFolderPrompt
import vitapmate.ui.EmptyState
import vitapmate.ui.INSIGHTS_SETTING
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalOpenInsights
import vitapmate.ui.LocalOpenNotice
import vitapmate.ui.LocalOpenOtpAutofill
import vitapmate.ui.LocalOpenPaused
import vitapmate.ui.LocalOpenUpdateUrl
import vitapmate.ui.LocalPage
import vitapmate.ui.LocalSignIn
import vitapmate.ui.LocalUser
import vitapmate.ui.PageHost
import vitapmate.ui.PausedStatusSheet
import vitapmate.ui.Route
import vitapmate.ui.ToastHost
import vitapmate.ui.noticeById
import vitapmate.ui.tagsAsResourceIds

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun App() {
    val session = AppStore.view.phase
    val host = LocalHostAppActions.current
    host.ReportAppDrawn { session !is AppPhase.Booting && session !is AppPhase.LoadingAccount }
    val user = session.user
    val signedIn = user != null
    val nav = rememberNav()
    LaunchedEffect(signedIn) {
        if (!signedIn && session !is AppPhase.Booting) nav.goTab(navTabs.first())
    }
    // A problem's "Sign in": signed in (VTOP rejected the password, or turned the saved details
    // down), they are fixed on the Account page in place, so the cache stays; signed out, the
    // login screen is already up.
    val signIn: () -> Unit = remember(nav) {
        {
            if (AppStore.view.account.username != null) {
                Log.info("ui.shell", "update password")
                nav.push(Route.Screen(ACCOUNT))
            } else {
                Log.info("ui.shell", "sign in again")
                nav.goTab(navTabs.first())
            }
        }
    }
    val pageHost = remember { PageHost { title, tag, actions, content -> ShellPage(title, tag, actions, content) } }
    val inspector = remember(nav) { InspectorOpener { nav.push(Route.FlowLog(it)) } }
    val openInsights: () -> Unit = remember(nav) {
        {
            Log.info("ui.shell", "open insights setting")
            nav.push(Route.Screen(INSIGHTS_SETTING))
        }
    }
    val clientConfig = AppStore.view.clientConfig
    val remoteUpdate = clientConfig.update
    val isDemo = AppStore.view.account.demo
    // At most one status sheet: opening either closes the other.
    var openNotice by remember { mutableStateOf<ClientNotice?>(null) }
    var openPaused by remember { mutableStateOf<PausedScope?>(null) }
    var openOtpAutofill by remember { mutableStateOf(false) }
    val showNotice: (ClientNotice) -> Unit = remember {
        { notice ->
            openPaused = null
            openNotice = notice
        }
    }
    val openVtop = { Platform.actions.openUrl("https://vtop.vitap.ac.in") }
    var offlineReadOverride by remember { mutableStateOf(false) }
    LaunchedEffect(remoteUpdate?.forceUpdate) {
        if (remoteUpdate?.forceUpdate != true) offlineReadOverride = false
    }
    val showUpdateRequired = host.updateBlocked || (!isDemo && remoteUpdate?.forceUpdate == true && !offlineReadOverride)
    val settingsEnv = remember(host) { host.makeSettingsEnv() }
    CompositionLocalProvider(
        LocalNav provides nav,
        LocalPage provides pageHost,
        LocalSettingsEnv provides settingsEnv,
        LocalInspector provides inspector,
        LocalSignIn provides signIn,
        LocalOpenInsights provides openInsights,
        LocalOpenNotice provides showNotice,
        LocalOpenOtpAutofill provides {
            if (!isDemo) openOtpAutofill = true
        },
        LocalOpenPaused provides { paused ->
            openNotice = null
            openPaused = paused
        },
        LocalOpenUpdateUrl provides { url -> host.openUpdateUrl(url) },
        LocalUser provides user,
    ) {
        // A phone-shaped column, centred, on wide windows (desktop browsers, tablets in landscape) so
        // lines and cards stay readable instead of stretching edge to edge; phones are narrower.
        Box(
            Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)
                .wrapContentWidth().widthIn(max = WideContentMaxWidth).fillMaxWidth().tagsAsResourceIds(),
        ) {
            if (showUpdateRequired) {
                val effectiveRemote = remoteUpdate.takeIf { !host.updateBlocked }
                val linkedNotice = effectiveRemote?.noticeId?.let { clientConfig.noticeById(it) }
                val canBrowseOffline = effectiveRemote?.allowOfflineRead == true && session is AppPhase.Ready
                UpdateRequired(
                    remoteUpdate = effectiveRemote,
                    config = clientConfig,
                    canBrowseOffline = canBrowseOffline,
                    onBrowseOffline = if (canBrowseOffline) ({ offlineReadOverride = true }) else null,
                    onReadNote = linkedNotice?.let { notice -> { showNotice(notice) } },
                    linkedNotice = linkedNotice,
                )
            } else {
                when (val s = session) {
                    AppPhase.Booting, is AppPhase.LoadingAccount -> {}
                    is AppPhase.BootFailed -> EmptyState(Lucide.TriangleAlert, "Couldn't start", Modifier.align(Alignment.Center), message = s.message)
                    AppPhase.SignedOut -> {
                        // Rust's status moves the app on once signed in; addresses a sign-out couldn't
                        // leave (offline) are left now, not at the next start.
                        LoginScreen { AppCore.leaveOldForwarding() }
                        (nav.top as? Route.FlowLog)?.let {
                            host.HostBackHandler { nav.pop() }
                            FlowScreen(it.flow)
                        }
                    }
                    is AppPhase.InviteGate -> InviteGateScreen(s.status)
                    is AppPhase.PickingSemester -> ChooseSemester()
                    is AppPhase.Onboarding -> Onboarding {
                        AppScope.launch { attempt { coreFlow("onboarding.done") { core, f -> core.onboardingDone(f) } } }
                    }
                    is AppPhase.Ready -> Shell(nav)
                }
                FetchOtpOverlay()
                VitianExpiredPrompt(nav, suppressed = openNotice != null || openPaused != null)
                val forcedOverridePill = if (offlineReadOverride && !isDemo && remoteUpdate?.forceUpdate == true) {
                    UpdatePill.RemoteAvailable(
                        version = remoteUpdate.latestVersion,
                        note = remoteUpdate.note ?: "Update required to keep syncing",
                        url = remoteUpdate.updateUrl,
                        isSideload = clientConfig.installChannel != InstallChannel.PLAY,
                    )
                } else {
                    null
                }
                UpdatePillHost(
                    overridePill = forcedOverridePill,
                    onOverrideStart = if (forcedOverridePill != null) ({ host.openUpdateUrl(forcedOverridePill.url) }) else null,
                    onOverrideClick = if (forcedOverridePill != null) ({ host.openUpdateUrl(forcedOverridePill.url) }) else null,
                    overrideDismissible = false,
                    isForcedOffline = forcedOverridePill != null,
                )
                ToastHost()
                DownloadFolderPrompt()
            }
            if (openOtpAutofill) {
                OtpAutofillSheet(onDismiss = { openOtpAutofill = false })
            }
            openNotice?.let { notice ->
                ClientNoticeSheet(
                    notice = notice,
                    config = clientConfig,
                    onDismiss = { openNotice = null },
                    onUpdate = { url ->
                        openNotice = null
                        host.openUpdateUrl(url)
                    },
                    onOpenVtop = {
                        openNotice = null
                        openVtop()
                    },
                )
            }
            openPaused?.let { paused ->
                PausedStatusSheet(
                    paused = paused,
                    config = clientConfig,
                    onDismiss = { openPaused = null },
                    onUpdate = { url ->
                        openPaused = null
                        host.openUpdateUrl(url)
                    },
                    onOpenVtop = if (paused.isVtopScope) {
                        {
                            openPaused = null
                            openVtop()
                        }
                    } else {
                        null
                    },
                    onCleared = { openPaused = null },
                )
            }
        }
    }
}

private val WideContentMaxWidth = 720.dp

private val AppPhase.user: String?
    get() = when (this) {
        AppPhase.Booting, is AppPhase.BootFailed, AppPhase.SignedOut -> null
        is AppPhase.LoadingAccount -> user
        is AppPhase.InviteGate -> user
        is AppPhase.PickingSemester -> user
        is AppPhase.Onboarding -> user
        is AppPhase.Ready -> user
    }
