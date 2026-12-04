package vitapmate.features.login

import vitapmate.data.attempt
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.AutofillStep
import vitapmate.core.Core
import vitapmate.core.OtpEntry
import vitapmate.core.OtpEntryListener
import vitapmate.core.OtpEntryView
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.Gmail
import vitapmate.observability.Log
import vitapmate.observability.flow

/**
 * One security-OTP prompt for VTOP's [vtopMessage] and the code mailed at [issuedAt] (unix
 * seconds). Its countdown, what may be submitted or resent, how VTOP's answer moves it on and its
 * auto-fill are Rust's [OtpEntry] (`rust/vtop-ffi/src/otp_entry.rs`), mirrored in [view]; this
 * keeps the code being typed and whether the sheet is collapsed. Flows are `<prefix>.submit_otp` /
 * `<prefix>.resend_otp` and lines go to [src]; the sheet adds `<prefix>.minimize_otp` /
 * `<prefix>.reopen_otp` (src `ui.otp`). With mail forwarding or Gmail set up, [autofill] fills in
 * the code.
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

    /** Runs when auto-fill puts a code in, while [autofill] runs. */
    private var onFill: (() -> Unit)? = null

    override fun onEntry(view: OtpEntryView) {
        main.post { this.view = view }
    }

    override fun onAutofill(step: AutofillStep) {
        main.post {
            when (step) {
                AutofillStep.Watching -> minimized = true
                is AutofillStep.Fill -> {
                    code = step.code
                    onFill?.invoke()
                }
                is AutofillStep.Ended -> {
                    if (step.open) minimized = false
                    // Settings shows forwarding and Gmail as they are now.
                    if (step.reload) AppScope.launch {
                        MailForwarding.load("autofill_stopped")
                        attempt { flow("gmail.account") { f -> withContext(Dispatchers.IO) { Gmail.load(AppCore.await(), f) } } }
                    }
                }
            }
        }
    }

    /** What filled in the code for the student, or what is being watched for it. */
    val source: String? get() = view.source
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
        // A code typed while forwarding may have raised the sheet's hint.
        AppScope.launch { MailForwarding.load("otp_accepted") }
        return true
    }

    suspend fun resend(core: Core) {
        if (attempt { flow("$prefix.resend_otp") { id -> entry.resend(core, id) } }.getOrDefault(false)) code = ""
    }

    /**
     * Rust's auto-fill for this round ([OtpEntry.autofill]): the prompt stays collapsed to its
     * pill while it waits, opens when no code came or VTOP rejected it, and [onCode] runs for each
     * code it puts in. Run it in a `LaunchedEffect(challenge, challenge.round)`. Never logs the code.
     */
    suspend fun autofill(core: Core, onCode: () -> Unit) {
        // Settings' copy of forwarding, for after this prompt; Rust reads its own.
        MailForwarding.load("otp")
        onFill = onCode
        try {
            entry.autofill(core, src)
            awaitCancellation()
        } finally {
            onFill = null
        }
    }
}
