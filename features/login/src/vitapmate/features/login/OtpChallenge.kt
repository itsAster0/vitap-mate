package vitapmate.features.login

import vitapmate.data.attempt
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.*
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.Core
import vitapmate.domain.CoreException
import vitapmate.domain.LiveTopic
import vitapmate.core.OtpEntry
import vitapmate.core.OtpEntryListener
import vitapmate.core.OtpEntryView
import vitapmate.domain.OtpSource
import vitapmate.domain.TunableKey
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.Gmail
import vitapmate.data.LiveWake
import vitapmate.data.Settings
import vitapmate.observability.Log
import vitapmate.observability.flow

/**
 * One security-OTP prompt for VTOP's [vtopMessage] and the code mailed at [issuedAt] (unix
 * seconds). Its countdown, what may be submitted or resent and how VTOP's answer moves it on are
 * Rust's [OtpEntry] (`rust/vtop-ffi/src/otp_entry.rs`), mirrored in [view]; this keeps the code
 * being typed and whether the sheet is collapsed. Flows are `<prefix>.submit_otp` /
 * `<prefix>.resend_otp` and lines go to [src]; the sheet adds `<prefix>.minimize_otp` /
 * `<prefix>.reopen_otp` (src `ui.otp`). With mail forwarding or Gmail set up ([OtpAutofill]),
 * [autofill] fills in the code.
 */
@Stable
class OtpChallenge(vtopMessage: String, issuedAt: Long, val prefix: String, private val src: String) : OtpEntryListener {
    private val main = Handler(Looper.getMainLooper())
    private val entry = OtpEntry(vtopMessage, issuedAt.toULong(), this)

    var view by mutableStateOf(entry.view())
        private set

    var code by mutableStateOf("")

    /** Collapsed into the pill; the code, countdown and error stay. */
    var minimized by mutableStateOf(false)

    /** The flow of the last submit, for a [vitapmate.data.Problem] made from what it threw. */
    var lastFlow = ""
        private set

    /** What filled in the code for the student, or what is being watched for it. */
    var source by mutableStateOf<String?>(null)
        private set

    /** The Gmail message the filled-in code came from, trashed (or marked read) once VTOP accepts it. */
    private var gmailOtp: Gmail.Otp? = null

    override fun onEntry(view: OtpEntryView) {
        main.post { this.view = view }
    }

    val remaining: Int get() = view.remaining.toInt()
    val message: String get() = view.message
    val error: String? get() = view.error
    val round: UInt get() = view.round
    val submitting: Boolean get() = view.submitting
    val resending: Boolean get() = view.resending
    val canResend: Boolean get() = view.canResend
    val canSubmit: Boolean get() = view.takesCode && code.length == 6

    /** A fresh sign-in under the same prompt mailed a code at [issuedAt] (unix seconds). */
    fun reissued(issuedAt: Long) = entry.reissued(issuedAt.toULong())

    /** The countdown, on Rust's runtime; run it in a `LaunchedEffect(challenge)`, which stops it. */
    suspend fun countDown(core: Core) {
        // The countdown is a nicety: without it the code can still be typed.
        if (attempt { entry.start(core, "$prefix.resend_otp") }.onFailure { Log.warn("ui.otp", "countdown not started: ${it::class.simpleName}") }.isFailure) return
        try {
            awaitCancellation()
        } finally {
            entry.stop()
        }
    }

    /** True once VTOP accepts the code; false when it turned it down or couldn't be reached. */
    suspend fun submit(core: Core): Boolean {
        if (!canSubmit) return false
        // The code as sent: auto-fill (or a late keystroke) may change [code] while VTOP answers.
        val sent = code
        val accepted = flow("$prefix.submit_otp") { id ->
            lastFlow = id
            entry.submit(core, id, sent)
        }
        if (!accepted) {
            // The student sees why and can type a code.
            if (entry.view().error != null) minimized = false
            return false
        }
        gmailOtp?.takeIf { it.code == sent }?.let { otp ->
            val flowId = lastFlow
            // Gmail clean-up runs after the prompt has closed.
            AppScope.launch { Gmail.tidyUp(otp, flowId) }
        }
        // A code typed while forwarding may have raised the sheet's hint.
        AppScope.launch { MailForwarding.load("otp_accepted") }
        return true
    }

    suspend fun resend(core: Core) {
        if (attempt { flow("$prefix.resend_otp") { id -> entry.resend(core, id) } }.getOrDefault(false)) code = ""
    }

    /**
     * Fills in the code by itself from the one [OtpAutofill.inUse]: the forwarded OTP (flow
     * `forwarding.poll`) or VTOP's mail in Gmail (flow `gmail.poll`). Each pull runs every
     * [TunableKey.OTP_POLL] (2 s) while the code is live, at most [PULL_TIMEOUT_MS]; a new code
     * Rust finds worth trying is filled in and [onCode] runs. The prompt stays collapsed to its
     * pill while it waits, and opens when no code came or VTOP rejected it. Run it in a
     * `LaunchedEffect(challenge, challenge.round)`, which cancels it. Never logs the code.
     */
    suspend fun autofill(onCode: () -> Unit) {
        MailForwarding.load("otp")
        val inUse = OtpAutofill.inUse()
        entry.autofill(inUse != null)
        when (inUse) {
            OtpSource.FORWARDING -> watch("forwarding.poll", "forwarded mail", onCode, LiveTopic.MAIL_INBOX) { id -> AppCore.await().fetchForwardedOtp(id, view.issuedAt.toLong()) }
            OtpSource.GMAIL -> {
                val tried = mutableSetOf<String>()
                watch("gmail.poll", "Gmail", onCode) { id ->
                    Gmail.findOtp(view.issuedAt.toLong(), tried, id)?.let { otp ->
                        tried += otp.messageId
                        gmailOtp = otp
                        otp.code
                    }
                }
            }
            null -> if (OtpAutofill.selected() == OtpSource.GMAIL && Gmail.account?.needsReconnect == true) source = "Gmail needs reconnecting: Settings → OTP auto-fill"
        }
    }

    private suspend fun watch(flowName: String, where: String, onCode: () -> Unit, wakeOn: LiveTopic? = null, pull: suspend (String) -> String?) = coroutineScope {
        source = "Watching your $where…"
        // The code fills in by itself: stay a pill until it comes or the wait ends.
        minimized = true
        flow(flowName) { id ->
            Log.info(src, "waiting for an otp from $where", id, mapOf("since" to "${view.issuedAt}"))
            var pulls = 0
            var filled = 0
            val wake = wakeOn?.let { LiveWake(this@coroutineScope, it) }
            var off = false
            try {
                // Polling goes on after a fill: an older code (sent up to a minute before this
                // round) can come first and be turned down, and the right one comes a moment later.
                while (entry.view().let { it.remaining > 0u && !it.done }) {
                    val found = try {
                        withTimeoutOrNull(PULL_TIMEOUT_MS) { withContext(Dispatchers.IO) { pull(id) } }
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Gmail.GmailException) {
                        Log.warn(src, "gmail pull failed: ${e.error.id}", id)
                        // Offline is worth another try; a revoked grant or a refusal isn't.
                        if (e.error !is Gmail.GmailError.Network) {
                            entry.autofillFailed(e.message.orEmpty())
                            break
                        }
                        null
                    } catch (e: CoreException.ForwardingOff) {
                        Log.info(src, "forwarding is off", id)
                        entry.autofillFailed(e.reason)
                        off = true
                        break
                    } catch (e: Throwable) {
                        Log.warn(src, "otp pull failed: ${e::class.simpleName}", id)
                        null
                    }
                    pulls++
                    if (found != null && entry.found(found)) {
                        filled++
                        code = found
                        source = "From your $where"
                        Log.info(src, "otp filled from $where", id, mapOf("pulls" to "$pulls"))
                        onCode()
                    }
                    val interval = Settings.tunable(TunableKey.OTP_POLL) * 1000L
                    if (wake != null) wake.next(interval) else delay(interval)
                }
            } finally {
                wake?.stop()
            }
            Log.info(src, if (filled == 0) "no otp from $where" else "no otp from $where accepted", id, mapOf("pulls" to "$pulls", "filled" to "$filled"))
            source = null
            // Nothing will come this round or the next: open, so the student types the code.
            val now = entry.view()
            if (off || (!now.resending && !now.willAutoResend)) minimized = false
            // Settings shows forwarding as it is now (forgotten when the address is gone).
            if (off) MailForwarding.load("forwarding_off")
        }
    }
}

private const val PULL_TIMEOUT_MS = 8_000L
