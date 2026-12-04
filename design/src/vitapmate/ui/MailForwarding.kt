package vitapmate.ui

import androidx.compose.runtime.*
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import vitapmate.core.CoreError
import vitapmate.core.Forwarding
import vitapmate.core.ForwardingAction
import vitapmate.core.ForwardingOp
import vitapmate.core.OtpSource
import vitapmate.core.ServerAction
import vitapmate.core.SettingChange
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.AppStore
import vitapmate.data.Settings
import vitapmate.data.askedOtp
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow

/** What the sheet says about the last action, in the sheet itself (the toasts sit under it). */
sealed interface ForwardingFeedback {
    val title: String
    val message: String

    data class Failed(override val title: String, override val message: String) : ForwardingFeedback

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
    /** Current forwarding state pushed from Rust ([AppStore.view]). */
    val status: Forwarding get() = AppStore.view.forwarding

    /** The student's action running, if any (UI-only spinner state). */
    var busy by mutableStateOf<ForwardingOp?>(null)
        private set

    /** The last action's failure or note, shown in the sheet, which covers the toasts. */
    var feedback by mutableStateOf<ForwardingFeedback?>(null)
        set

    /** Whether the OTP prompt fills in forwarded codes (Rust's `ForwardingUses`). */
    val usableForAutofill get() = status.uses().usableForAutofill

    /** Whether background sync may sign in with forwarded codes (Rust's `ForwardingUses`). */
    val readyForSync get() = status.uses().readyForSync

    /** Held by each call into Rust that hits the network: a quiet check never runs beside an action. */
    private val calls = Mutex()

    /** Orders local progress writes with each other without ever waiting behind network [calls]. */
    private val writes = Mutex()

    // Outlives the sheet: closing it mid-way would drop Rust's call between edge requests, leaving
    // an address made on the edge but not saved here (or not tied to the student), or half removed.

    /** Makes or joins the address; runs on after the sheet closes. */
    fun setUp() {
        AppScope.launch {
            run(ForwardingOp.SETUP) { id -> AppCore.await().forwardingAction(id, ForwardingAction.SET_UP) }
                ?.let { Settings.set(SettingChange.OtpSource(OtpSource.FORWARDING)) }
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

    /** Marks setup done once Gmail's confirmation arrived; no network. */
    fun markDone() {
        AppScope.launch { write(ForwardingOp.MARK_DONE, ForwardingAction.MARK_DONE) }
    }

    /** The student opened Gmail's confirm link: the sheet moves on to the filter. No network. */
    fun openedConfirm() {
        AppScope.launch { write(ForwardingOp.CONFIRM, ForwardingAction.OPENED_CONFIRM) }
    }

    /** Sets the shown Gmail confirmation aside (another Gmail asked, say). No network. */
    fun ignoreConfirm() {
        AppScope.launch { write(ForwardingOp.IGNORE_CONFIRM, ForwardingAction.IGNORE_CONFIRM) }
    }

    /** Hides the typed-OTP hint until another OTP is typed. No network. */
    fun dismissHint() {
        AppScope.launch { write(ForwardingOp.DISMISS, ForwardingAction.DISMISS_HINT) }
    }

    /** Takes this phone off the address; runs on after the sheet closes. */
    fun turnOff() {
        AppScope.launch {
            run(ForwardingOp.TURN_OFF) { id -> AppCore.await().forwardingAction(id, ForwardingAction.TURN_OFF) }
        }
    }

    /** Deletes the address for every phone on it; runs on after the sheet closes. */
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
                val value = withContext(Dispatchers.IO) { AppCore.await().forwardingAction(id, ForwardingAction.CHECK) }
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

    /** A note for the sheet (and a toast for when it's closed). */
    fun note(title: String, message: String) {
        feedback = ForwardingFeedback.Note(title, message)
        showToast(title, message)
    }

    /** A failure for the sheet (and a toast for when it's closed). */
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
                    val value = withContext(Dispatchers.IO) { AppCore.await().forwardingAction(id, action) }
                    log(value, id, "action" to op.tag())
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Log.warn("ui.forwarding", "${op.tag()} failed: ${e::class.simpleName}", flowId)
            problem(e).let { failed(it.first, it.second) }
        }
    }

    /** [op] as flow `forwarding.<tag>`, after any quiet check; a failure is a toast. */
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
                    withContext(Dispatchers.IO) { call(id) }.also { log(it, id, "action" to op.tag()) }
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Log.warn("ui.forwarding", "${op.tag()} failed: ${e::class.simpleName}", flowId)
            askedOtp(e)
            problem(e).let { failed(it.first, it.second) }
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

    private fun problem(e: Throwable): Pair<String, String> = when (e) {
        is CoreError.Offline -> "Couldn't reach the server" to "Check your connection and try again."
        is CoreError.OtpRequired -> "Verify your sign-in" to "VTOP wants the OTP first; enter it, then try again."
        is CoreError.NotSignedIn -> "Sign-in needed" to "Sign in to VTOP, then try again."
        is CoreError.ConsentDenied -> "Not set up yet" to "The server doesn't know this phone yet. Try again while signed in to VTOP."
        is CoreError.RegnoNotShared -> "Not shared" to "Mail forwarding needs your registration number on the vitapmate server."
        is CoreError.VtopUnavailable -> "VTOP is down" to "Try again in a few minutes."
        is CoreError.ForwardingOff -> "Mail forwarding is off" to e.reason
        is CoreError.Other -> "Mail forwarding" to e.reason
        else -> "Something went wrong" to "Try again; if it keeps happening, share the log from the Inspector."
    }
}
