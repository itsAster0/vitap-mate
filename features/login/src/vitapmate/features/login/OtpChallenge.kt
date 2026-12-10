package vitapmate.features.login

import vitapmate.data.attempt
import androidx.compose.runtime.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.withContext
import vitapmate.core.AutofillStep
import vitapmate.core.Core
import vitapmate.core.OtpEntry
import vitapmate.core.OtpEntryListener
import vitapmate.core.OtpEntryView
import vitapmate.core.otpCodeIsValid
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.platform.postMain

/**
 * One security-OTP prompt for VTOP's [vtopMessage] and the code mailed at [issuedAt] (unix
 * seconds). Its countdown, what may be submitted or resent, how VTOP's answer moves it on and its
 * auto-fill are Rust's [OtpEntry] (`rust/vmate-core/src/otp_entry.rs`), mirrored in [view]; this
 * keeps the code being typed and whether the sheet is collapsed. Flows are `<prefix>.submit_otp` /
 * `<prefix>.resend_otp` and lines go to [src]; the sheet adds `<prefix>.minimize_otp` /
 * `<prefix>.reopen_otp` (src `ui.otp`). With mail forwarding or Gmail set up, [autofill] fills in
 * the code.
 */
enum class OtpPresentation {
    /** Full-width actionable dock pill above the nav bar (`VTOP code sent · 2:48 · Enter · ×`). */
    Dock,

    /** Small centered pill in the middle above the nav bar (`OTP · 2:48`). */
    Compact,

    /** Compact half-sheet for entering or pasting the code. */
    Sheet,
}

@Stable
class OtpChallenge(
    vtopMessage: String,
    issuedAt: Long,
    val prefix: String,
    private val src: String,
    initialPresentation: OtpPresentation = OtpPresentation.Sheet,
) : OtpEntryListener {
    private val entry = OtpEntry(vtopMessage, issuedAt.toULong(), this)

    var view by mutableStateOf(entry.view())
        private set

    var code by mutableStateOf("")

    var presentation by mutableStateOf(initialPresentation)

    var lastFlow = ""
        private set

    private var onFill: (() -> Unit)? = null

    override fun onEntry(view: OtpEntryView) {
        postMain { this.view = view }
    }

    override fun onAutofill(step: AutofillStep) {
        postMain {
            when (step) {
                AutofillStep.Watching -> presentation = OtpPresentation.Compact
                is AutofillStep.Fill -> {
                    code = step.code
                    onFill?.invoke()
                }
                is AutofillStep.Ended -> if (step.open) presentation = OtpPresentation.Sheet
            }
        }
    }

    val source: String? get() = view.source
    val remaining: Int get() = view.remaining.toInt()
    val message: String get() = view.message
    val error: String? get() = view.error
    val round: UInt get() = view.round
    val submitting: Boolean get() = view.submitting
    val resending: Boolean get() = view.resending
    val canResend: Boolean get() = view.canResend
    val canSubmit: Boolean get() = view.takesCode && otpCodeIsValid(code)

    suspend fun reissued(issuedAt: Long) = withContext(Dispatchers.IO) { entry.reissued(issuedAt.toULong()) }

    suspend fun countDown(core: Core) {
        // The countdown is a nicety: without it the code can still be typed.
        if (attempt { withContext(Dispatchers.IO) { entry.start(core, "$prefix.resend_otp") } }.onFailure { Log.warn("ui.otp", "countdown not started: ${it::class.simpleName}") }.isFailure) return
        try {
            awaitCancellation()
        } finally {
            withContext(NonCancellable + Dispatchers.IO) { entry.stop() }
        }
    }

    suspend fun submit(core: Core): Boolean {
        if (!canSubmit) return false
        // The code as sent: auto-fill (or a late keystroke) may change [code] while VTOP answers.
        val sent = code
        val accepted = flow("$prefix.submit_otp") { id ->
            lastFlow = id
            withContext(Dispatchers.IO) { entry.submit(core, id, sent) }
        }
        if (!accepted) {
            // The student sees why and can type a code.
            if (withContext(Dispatchers.IO) { entry.view().error } != null) presentation = OtpPresentation.Sheet
            return false
        }
        return true
    }

    suspend fun resend(core: Core) {
        if (attempt { flow("$prefix.resend_otp") { id -> withContext(Dispatchers.IO) { entry.resend(core, id) } } }.getOrDefault(false)) code = ""
    }

    /**
     * Rust's auto-fill for this round ([OtpEntry.autofill]): the prompt stays collapsed to its
     * pill while it waits, opens when no code came or VTOP rejected it, and [onCode] runs for each
     * code it puts in. Run it in a `LaunchedEffect(challenge, challenge.round)`. Never logs the code.
     */
    suspend fun autofill(core: Core, onCode: () -> Unit) {
        onFill = onCode
        try {
            withContext(Dispatchers.IO) { entry.autofill(core, src) }
            awaitCancellation()
        } finally {
            onFill = null
        }
    }
}
