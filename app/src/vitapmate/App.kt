package vitapmate

import androidx.activity.compose.BackHandler
import androidx.activity.compose.ReportDrawnWhen
import vitapmate.data.AppStore
import vitapmate.data.username
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.TriangleAlert
import kotlinx.coroutines.launch
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.coreFlow
import vitapmate.core.AppPhase
import vitapmate.core.CustomRow
import vitapmate.data.InspectorOpener
import vitapmate.data.LocalInspector
import vitapmate.data.attempt
import vitapmate.features.developer.FlowScreen
import vitapmate.features.docs.MessTimingsSheet
import vitapmate.features.docs.messTimingsSummary
import vitapmate.features.login.ChooseSemester
import vitapmate.features.login.FetchOtpOverlay
import vitapmate.features.login.InviteGateScreen
import vitapmate.features.login.LoginScreen
import vitapmate.features.login.OtpAutofillSheet
import vitapmate.features.settings.AppIcon
import vitapmate.features.settings.LocalSettingsEnv
import vitapmate.features.settings.SettingsEnv
import vitapmate.observability.Log
import vitapmate.ui.ACCOUNT
import vitapmate.ui.DownloadFolderPrompt
import vitapmate.ui.EmptyState
import vitapmate.ui.INSIGHTS_SETTING
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalOpenInsights
import vitapmate.ui.LocalPage
import vitapmate.ui.LocalSignIn
import vitapmate.ui.LocalUser
import vitapmate.ui.PageHost
import vitapmate.ui.Route
import vitapmate.ui.ToastHost

@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun App() {
    val session = AppStore.view.phase
    ReportDrawnWhen { session !is AppPhase.Booting && session !is AppPhase.LoadingAccount }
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
    if (PlayUpdate.blocked) return UpdateRequired()
    val context = LocalContext.current
    val app = remember(context) { context.applicationContext }
    val settingsEnv = remember(context, app) {
        SettingsEnv(
            classModeSupported = ClassMode::supported,
            classModeGranted = { ClassMode.granted(app) },
            allowClassMode = { ClassMode.allow(context) },
            liveUpdatesSupported = LiveUpdates::supported,
            liveUpdatesPromotable = { LiveUpdates.promotable(app) },
            refreshLiveUpdates = { trigger -> LiveUpdates.refresh(app, trigger); LiveUpdates.outings(app, trigger) },
            syncAvailable = BackgroundSync::available,
            applySync = { BackgroundSync.apply(app) },
            refreshWidgets = { Widgets.refresh(app) },
            onInsightsChanged = {
                Widgets.refresh(app)
                LiveUpdates.refresh(app, "settings.insights")
                ClassMode.refresh(app, "classmode.insights")
                CalendarSync.sync(app, "calendar.insights")
            },
            otpAutofillSheet = { onDismiss -> OtpAutofillSheet(onDismiss) },
            messTimingsSummary = { messTimingsSummary() },
            messTimingsSheet = { onDismiss -> MessTimingsSheet(onDismiss) },
            extraCustomRow = { id ->
                when (id) {
                    CustomRow.CLASS_MODE -> ClassModeSetting()
                    CustomRow.ASSISTANT -> AssistantSetting()
                    CustomRow.CALENDAR -> CalendarSync.Setting()
                    else -> Unit
                }
            },
            navTabs = { navTabs },
            tabChoices = tabChoices,
            featureById = ::featureById,
            featureAvailable = ::available,
            messOrExamsId = MessOrExams.ID,
            launcherForeground = R.drawable.ic_launcher_foreground,
            launcherForegroundLight = R.drawable.ic_launcher_foreground_light,
            splashStyle = ::splashStyleOf,
        )
    }
    CompositionLocalProvider(
        LocalNav provides nav,
        LocalPage provides pageHost,
        LocalSettingsEnv provides settingsEnv,
        LocalInspector provides inspector,
        LocalSignIn provides signIn,
        LocalOpenInsights provides openInsights,
        LocalUser provides user,
    ) {
        Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).semantics { testTagsAsResourceId = true }) {
            when (val s = session) {
                AppPhase.Booting, is AppPhase.LoadingAccount -> {}
                is AppPhase.BootFailed -> EmptyState(Lucide.TriangleAlert, "Couldn't start", Modifier.align(Alignment.Center), message = s.message)
                AppPhase.SignedOut -> {
                    // Rust's status moves the app on once signed in; addresses a sign-out couldn't
                    // leave (offline) are left now, not at the next start.
                    LoginScreen { AppCore.leaveOldForwarding() }
                    (nav.top as? Route.FlowLog)?.let {
                        BackHandler { nav.pop() }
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
            VitianExpiredPrompt(nav)
            UpdatePillHost()
            ToastHost()
            DownloadFolderPrompt()
        }
    }
}

private val AppPhase.user: String?
    get() = when (this) {
        AppPhase.Booting, is AppPhase.BootFailed, AppPhase.SignedOut -> null
        is AppPhase.LoadingAccount -> user
        is AppPhase.InviteGate -> user
        is AppPhase.PickingSemester -> user
        is AppPhase.Onboarding -> user
        is AppPhase.Ready -> user
    }

internal fun splashStyleOf(icon: AppIcon): Int = when (icon) {
    AppIcon.Yellow -> 0
    AppIcon.Orange -> R.style.Splash_Orange
    AppIcon.Green -> R.style.Splash_Green
    AppIcon.Blue -> R.style.Splash_Blue
    AppIcon.White -> R.style.Splash_White
}
