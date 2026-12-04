package vitapmate

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.semantics.*
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.TriangleAlert
import vitapmate.data.AccountWatch
import kotlinx.coroutines.launch
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.SessionPhase
import vitapmate.data.coreFlow
import vitapmate.domain.AppPhase
import vitapmate.data.InspectorOpener
import vitapmate.data.LocalInspector
import vitapmate.data.attempt
import vitapmate.features.login.ChooseSemester
import vitapmate.features.login.FetchOtpOverlay
import vitapmate.features.login.LoginScreen
import vitapmate.observability.Log
import vitapmate.ui.DownloadFolderPrompt
import vitapmate.ui.EmptyState
import vitapmate.ui.LocalOpenInsights
import vitapmate.ui.LocalSignIn
import vitapmate.ui.ToastHost

/**
 * Rust's [AppPhase] ([SessionPhase]), following who is signed in: signed out, the login screen;
 * signed in without a semester picked: [ChooseSemester] (the first time, [Onboarding] after it);
 * then the shell. Any screen's "Details" opens a flow here.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun App() {
    val session = SessionPhase.phase
    val user = session.user
    val signedIn = user != null
    val nav = rememberNav()
    // Signed out (here, or the saved account gone): the login screen, on the first tab after.
    LaunchedEffect(signedIn) {
        if (!signedIn && session !is AppPhase.Booting) nav.goTab(navTabs.first())
    }
    // A problem's "Sign in": signed in (VTOP rejected the password, or turned the saved details
    // down), they are fixed on the Account page in place, so the cache stays; signed out, the
    // login screen is already up.
    val signIn: () -> Unit = {
        if (AccountWatch.username != null) {
            Log.info("ui.shell", "update password")
            nav.push(Route.Screen(ACCOUNT))
        } else {
            Log.info("ui.shell", "sign in again")
            nav.goTab(navTabs.first())
        }
    }
    // Update priority 5: nothing of the app until it's updated.
    if (PlayUpdate.blocked) return UpdateRequired()
    CompositionLocalProvider(
        LocalNav provides nav,
        LocalInspector provides InspectorOpener { nav.push(Route.FlowLog(it)) },
        LocalSignIn provides signIn,
        LocalOpenInsights provides {
            Log.info("ui.shell", "open insights setting")
            nav.push(Route.Screen(INSIGHTS_SETTING))
        },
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
                    // Signed out, the only screen over the login is a flow opened from "Details".
                    (nav.top as? Route.FlowLog)?.let {
                        BackHandler { nav.pop() }
                        FlowScreen(it.flow)
                    }
                }
                is AppPhase.PickingSemester -> ChooseSemester()
                is AppPhase.Onboarding -> Onboarding {
                    AppScope.launch { attempt { coreFlow("onboarding.done") { core, f -> core.onboardingDone(f) } } }
                }
                is AppPhase.Ready -> Shell(nav)
            }
            FetchOtpOverlay()
            UpdatePillHost()
            ToastHost()
            DownloadFolderPrompt()
        }
    }
}

/** The signed-in username, for the avatar; null signed out. */
private val AppPhase.user: String?
    get() = when (this) {
        AppPhase.Booting, is AppPhase.BootFailed, AppPhase.SignedOut -> null
        is AppPhase.LoadingAccount -> user
        is AppPhase.PickingSemester -> user
        is AppPhase.Onboarding -> user
        is AppPhase.Ready -> user
    }
