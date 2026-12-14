package vitapmate.ui

import androidx.compose.runtime.*
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import vitapmate.platform.IoDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import vitapmate.core.CoreError
import vitapmate.core.Forwarding
import vitapmate.core.ForwardingAction
import vitapmate.core.ForwardingOp
import vitapmate.core.ServerAction
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.AppStore
import vitapmate.data.askedOtp
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow

sealed interface ForwardingFeedback {
    val title: String
    val message: String

    data class Failed(override val title: String, override val message: String) : ForwardingFeedback

    data class InviteRequired(override val title: String, override val message: String) : ForwardingFeedback

    data class Note(override val title: String, override val message: String) : ForwardingFeedback
}

/**
 * This phone's mail-forwarding address (Rust's `forwarding.rs`), for Settings → Account → Mail
 * forwarding, its sheet and the OTP prompt's auto-fill. Status is pushed directly through
 * [AppStore.view]; Kotlin holds only temporary sheet UI state ([busy], [feedback]). Flows
 * `forwarding.setup/check/done/off/delete`, lines `ui.forwarding`, reported to [StateRegistry] as
 * `forwarding`. Never logs the address's keys, codes or mail.
 */
object MailForwarding {
    val status: Forwarding get() = AppStore.view.forwarding

    var busy by mutableStateOf<ForwardingOp?>(null)
        private set

    var feedback by mutableStateOf<ForwardingFeedback?>(null)
        set

    val usableForAutofill get() = status.uses().usableForAutofill

    val readyForSync get() = status.uses().readyForSync

    /** Held by each call into Rust that hits the network: a quiet check never runs beside an action. */
    private val calls = Mutex()

    /** Orders local progress writes with each other without ever waiting behind network [calls]. */
    private val writes = Mutex()

    // Outlives the sheet: closing it mid-way would drop Rust's call between edge requests, leaving
    // an address made on the edge but not saved here (or not tied to the student), or half removed.

    fun setUp() {
        AppScope.launch {
            run(ForwardingOp.SETUP) { id -> AppCore.await().forwardingAction(id, ForwardingAction.SET_UP) }
        }
    }

    /**
     * Pulls the latest forwarded mail. A [quiet] one (the sheet watching the inbox) is skipped
     * while an action runs, doesn't mark the sheet busy (so its buttons don't flicker on each
     * check) and shows no toasts.
     */
    suspend fun check(quiet: Boolean = false) {
        if (quiet) return poll()
        val before = status.lastMailAt()
        val after = run(ForwardingOp.CHECK) { id -> AppCore.await().forwardingAction(id, ForwardingAction.CHECK) } ?: return
        if (after is Forwarding.Waiting && after.lastMailAt == before) {
            note("Nothing yet", "No mail has reached your address in the last 5 minutes. Gmail can take a minute.")
        }
    }

    fun markDone() {
        AppScope.launch { write(ForwardingOp.MARK_DONE, ForwardingAction.MARK_DONE) }
    }

    fun openedConfirm() {
        AppScope.launch { write(ForwardingOp.CONFIRM, ForwardingAction.OPENED_CONFIRM) }
    }

    fun ignoreConfirm() {
        AppScope.launch { write(ForwardingOp.IGNORE_CONFIRM, ForwardingAction.IGNORE_CONFIRM) }
    }

    fun dismissHint() {
        AppScope.launch { write(ForwardingOp.DISMISS, ForwardingAction.DISMISS_HINT) }
    }

    fun turnOff() {
        AppScope.launch {
            run(ForwardingOp.TURN_OFF) { id -> AppCore.await().forwardingAction(id, ForwardingAction.TURN_OFF) }
        }
    }

    fun deleteEverywhere() {
        AppScope.launch {
            run(ForwardingOp.DELETE) { id ->
                AppCore.await().serverAction(id, ServerAction.DeleteForwardingEverywhere)
                AppStore.flow.value.forwarding
            }
        }
    }

    private suspend fun poll(): Unit = withContext(Dispatchers.Main.immediate) {
        if (busy != null || !calls.tryLock()) return@withContext
        var flowId = ""
        try {
            flow("forwarding.check") { id ->
                flowId = id
                val value = withContext(IoDispatcher) { AppCore.await().forwardingAction(id, ForwardingAction.CHECK) }
                log(value, id, "action" to ForwardingOp.CHECK.tag())
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Log.warn("ui.forwarding", "check failed: ${e::class.simpleName}", flowId)
            askedOtp(e)
        } finally {
            calls.unlock()
        }
    }

    fun note(title: String, message: String) {
        feedback = ForwardingFeedback.Note(title, message)
        showToast(title, message)
    }

    fun failed(title: String, message: String) {
        feedback = ForwardingFeedback.Failed(title, message)
        showToast(title, message)
    }

    /**
     * Local [op] as flow `forwarding.<tag>`: never dropped or queued behind [calls], as Rust orders
     * it with the network calls itself.
     */
    private suspend fun write(op: ForwardingOp, action: ForwardingAction): Unit = withContext(Dispatchers.Main.immediate) {
        var flowId = ""
        try {
            writes.withLock {
                flow("forwarding.${op.tag()}") { id ->
                    flowId = id
                    val value = withContext(IoDispatcher) { AppCore.await().forwardingAction(id, action) }
                    log(value, id, "action" to op.tag())
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Log.warn("ui.forwarding", "${op.tag()} failed: ${e::class.simpleName}", flowId)
            feedback = feedbackFor(e)
        }
    }

    private suspend fun run(op: ForwardingOp, call: suspend (String) -> Forwarding): Forwarding? = withContext(Dispatchers.Main.immediate) {
        if (busy != null) return@withContext null
        busy = op
        feedback = null
        report(status)
        var flowId = ""
        try {
            calls.withLock {
                flow("forwarding.${op.tag()}") { id ->
                    flowId = id
                    withContext(IoDispatcher) { call(id) }.also { log(it, id, "action" to op.tag()) }
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Log.warn("ui.forwarding", "${op.tag()} failed: ${e::class.simpleName}", flowId)
            askedOtp(e)
            feedback = feedbackFor(e)
            null
        } finally {
            busy = null
            report(status)
        }
    }

    private fun log(value: Forwarding, flow: String, vararg extra: Pair<String, String>) {
        val (state, fields) = when (value) {
            is Forwarding.Off -> "off" to mapOf()
            is Forwarding.Waiting -> "waiting" to mapOf("confirmation" to "${value.confirmation != null}", "last_mail_at" to "${value.lastMailAt}")
            is Forwarding.On -> "on" to mapOf("confirmation" to "${value.confirmation != null}", "last_mail_at" to "${value.lastMailAt}", "last_otp_at" to "${value.lastOtpAt}")
        }
        Log.info("ui.forwarding", state, flow, fields + extra)
        report(value)
    }

    private fun report(s: Forwarding) {
        StateRegistry.report(
            "forwarding",
            mapOf(
                "state" to s::class.simpleName?.uppercase(),
                "hasAddress" to (s !is Forwarding.Off),
                "confirmation" to ((s as? Forwarding.Waiting)?.confirmation != null || (s as? Forwarding.On)?.confirmation != null),
                "lastMailAt" to s.lastMailAt(),
                "lastOtpAt" to (s as? Forwarding.On)?.lastOtpAt,
                "busy" to busy?.tag(),
            ),
        )
    }

    private fun feedbackFor(e: Throwable): ForwardingFeedback = when (e) {
        is CoreError.NotInvited -> ForwardingFeedback.InviteRequired("Invite required", e.reason)
        else -> problem(e).let { ForwardingFeedback.Failed(it.first, it.second) }
    }

    private fun problem(e: Throwable): Pair<String, String> = when (e) {
        is CoreError.Offline -> "Couldn't reach the server" to "Check your connection and try again."
        is CoreError.OtpRequired -> "Enter your VTOP OTP" to "Complete VTOP's OTP check first, then try again."
        is CoreError.NotSignedIn -> "Sign-in needed" to "Sign in to VTOP, then try again."
        is CoreError.ConsentDenied -> "Phone not linked yet" to "Sign in to VTOP first so we can verify this phone, then try again."
        is CoreError.RegnoNotShared -> "Registration number needed" to "Allow sharing your registration number so Vitap Mate can set up your OTP address."
        is CoreError.VtopUnavailable -> "VTOP is down" to "Try again in a few minutes."
        is CoreError.ForwardingOff -> "Mail forwarding is off" to e.reason
        is CoreError.Other -> "Mail forwarding" to e.reason
        else -> "Something went wrong" to "Please try again in a moment."
    }
}
