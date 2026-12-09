package vitapmate

import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.ShieldX
import vitapmate.core.AppPhase
import vitapmate.core.ConsentAsk
import vitapmate.core.VitianStatus
import vitapmate.data.AppStore
import vitapmate.data.OtpPrompt
import vitapmate.data.demo
import vitapmate.features.account.VitianBackupSheet
import vitapmate.observability.Log
import vitapmate.ui.AppDialog
import vitapmate.ui.Nav
import vitapmate.ui.Route
import vitapmate.ui.VITIAN_BACKUP

/**
 * Prompts the student once per expiry to renew their VITian backup session when the screen is clear.
 * [suppressed] holds the prompt back (a status sheet is open) without losing its saved state.
 */
@Composable
fun VitianExpiredPrompt(nav: Nav, suppressed: Boolean = false) {
    val phase = AppStore.view.phase
    val vitian = AppStore.view.vitian
    val expiredAt = (vitian.status as? VitianStatus.Expired)?.linkedAt
    val eligible = phase is AppPhase.Ready &&
        !AppStore.view.account.demo &&
        AppStore.view.features.vitianBackup &&
        vitian.available &&
        vitian.enabled &&
        expiredAt != null

    var dismissedAt by rememberSaveable { mutableStateOf<Long?>(null) }
    var renewing by rememberSaveable { mutableStateOf(false) }

    LaunchedEffect(phase is AppPhase.Ready) {
        if (phase !is AppPhase.Ready) renewing = false
    }

    val otpOpen by OtpPrompt.challenge.collectAsState()
    val onBackupScreen = (nav.top as? Route.Screen)?.id == VITIAN_BACKUP
    val shouldAsk = eligible &&
        !suppressed &&
        dismissedAt != expiredAt &&
        !renewing &&
        otpOpen == null &&
        AppStore.view.consent is ConsentAsk.None &&
        !onBackupScreen

    if (shouldAsk) {
        AppDialog(
            onDismiss = {
                Log.info("ui.vitian", "expired prompt dismissed")
                dismissedAt = expiredAt
            },
            title = "VITian backup expired",
            confirm = "Renew",
            onConfirm = {
                Log.info("ui.vitian", "expired prompt renew")
                dismissedAt = expiredAt
                renewing = true
            },
            icon = Lucide.ShieldX,
            confirmTag = "vitian.expired.renew",
            dismiss = "Later",
            dismissTag = "vitian.expired.later",
        ) {
            Text("Your VITian backup session ended, so refreshes will ask for VTOP OTP again. Renew it now with a quick email code?")
        }
    }

    if (renewing) {
        VitianBackupSheet(autoConnect = true) { renewing = false }
    }
}
