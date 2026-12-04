package vitapmate.features.login

import vitapmate.ui.MailForwarding

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import com.composables.icons.lucide.Forward
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.core.Forwarding
import vitapmate.core.LiveTopic
import vitapmate.data.Foreground
import vitapmate.data.LiveWake
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.Space

/** While the address waits for Gmail's confirmation, the inbox is checked this often. */
private const val WAITING_POLL_MS = 5_000L

/**
 * Mail forwarding in the OTP auto-fill sheet (the Flutter app's `MailForwardingPage`): off, a
 * button that makes (or joins) the student's address; then the address with a copy button, the
 * status, Gmail's confirmation once it arrives, the three Gmail steps, Check and Turn off. While
 * waiting for Gmail's mail the inbox is checked every 5 s. Test tags `forwarding.*`.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun ForwardingContent() {
    val scope = rememberCoroutineScope()
    val status = MailForwarding.status
    var confirmOff by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        MailForwarding.feedback = null
        flow("forwarding.open") { Log.info("ui.forwarding", "open", it, mapOf("state" to "${status?.let { it::class.simpleName?.uppercase() }}")) }
        MailForwarding.load("open")
        // Waiting is checked by the watch below; a hint may be stale since the OTP that raised it.
        if ((MailForwarding.status as? Forwarding.On)?.worthQuietCheck() == true) MailForwarding.check(quiet = true)
    }
    // Back from Chrome (Gmail's confirm link or the filter): the inbox may have changed while the
    // live socket was closed in the background.
    LaunchedEffect(Unit) {
        var seen = Foreground.resumes
        snapshotFlow { Foreground.resumes }.collect { resumes ->
            if (resumes == seen) return@collect
            seen = resumes
            if (MailForwarding.status?.worthQuietCheck() == true) MailForwarding.check(quiet = true)
        }
    }
    // Keyed on the address: a rejoin onto a new one starts a fresh watch. Not while rejoining,
    // where the server doesn't know this phone on the address yet.
    val watched = status?.watchedAddress()
    LaunchedEffect(watched) {
        if (watched == null) return@LaunchedEffect
        // Checks again when the server says the inbox changed; every few seconds only while the
        // live socket is down.
        val wake = LiveWake(this, LiveTopic.MAIL_INBOX)
        try {
            while (MailForwarding.status?.watchedAddress() == watched) {
                MailForwarding.check(quiet = true)
                wake.next(WAITING_POLL_MS)
            }
        } finally {
            wake.stop()
        }
    }
    when (status) {
        null -> Box(Modifier.fillMaxWidth().padding(Space.xl), Alignment.Center) { LoadingIndicator() }
        is Forwarding.Off -> ForwardingIntro(MailForwarding::setUp)
        is Forwarding.Waiting, is Forwarding.On -> ForwardingSetup(
            status,
            onCheck = { scope.launch { MailForwarding.check() } },
            onDone = MailForwarding::markDone,
            onOff = { confirmOff = true },
        )
    }
    if (confirmOff) {
        ForwardingConfirmSheet(
            onDismiss = { confirmOff = false },
            icon = Lucide.Forward,
            title = "Turn off forwarding?",
            body = "This phone stops getting forwarded OTPs. If no other phone uses the address, it's deleted and mail sent to it is rejected.",
            confirmLabel = "Turn off",
            confirmTag = "forwarding.off.confirm",
            dismissTag = "forwarding.off.cancel",
            sheetTag = "forwarding.off.sheet",
            target = status.cleanupTarget(),
            onConfirm = {
                confirmOff = false
                MailForwarding.turnOff()
            },
        )
    }
}
