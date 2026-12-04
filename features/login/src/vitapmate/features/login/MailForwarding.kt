package vitapmate.features.login

import androidx.compose.runtime.*
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import vitapmate.domain.CoreException
import vitapmate.domain.Forwarding
import vitapmate.domain.ForwardingOp
import vitapmate.domain.ForwardingPhase
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.domain.OtpSource
import vitapmate.data.Settings
import vitapmate.data.askedOtp
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.ui.showToast

/** What the sheet says about the last action, in the sheet itself (the toasts sit under it). */
sealed interface ForwardingFeedback {
    val title: String
    val message: String

    data class Failed(override val title: String, override val message: String) : ForwardingFeedback

    data class Note(override val title: String, override val message: String) : ForwardingFeedback
}

/**
 * This phone's mail-forwarding address (Rust's `forwarding.rs`), for Settings → Account → Mail
 * forwarding, its sheet and the OTP prompt's auto-fill. Flows `forwarding.status/setup/check/done/off/delete`,
 * lines `ui.forwarding`, reported to [StateRegistry] as `forwarding`. Never logs the address's
 * keys, codes or mail.
 */
object MailForwarding {
    /** Compose state, written on the main thread only ([load], [poll] and [run] go there), so start-if-idle is atomic. */
    var phase by mutableStateOf<ForwardingPhase>(ForwardingPhase.Idle(null))
        private set

    val status get() = phase.status()

    /** The student's action running, if any. */
    val busy get() = phase.busy()

    /** The last action's failure or note, shown in the sheet, which covers the toasts. */
    var feedback by mutableStateOf<ForwardingFeedback?>(null)
        internal set

    /** Bumped on every local write, so an older in-flight read/poll/action never stomps its result. */
    private var writeSeq = 0

    /** Whether the OTP prompt fills in forwarded codes (Rust's `ForwardingUses`). */
    val usableForAutofill get() = status?.uses()?.usableForAutofill == true

    /** Whether background sync may sign in with forwarded codes (Rust's `ForwardingUses`). */
    val readyForSync get() = status?.uses()?.readyForSync == true

    /** Held by each call into Rust that hits the network: a quiet check never runs beside an action. */
    private val calls = Mutex()

    /** Orders local progress writes with each other without ever waiting behind network [calls]. */
    private val writes = Mutex()

    /** Reads the saved status (no network); while an action runs, its own result shows instead. */
    suspend fun load(trigger: String): Unit = withContext(Dispatchers.Main.immediate) {
        val seq = writeSeq
        try {
            flow("forwarding.status") { id ->
                val value = withContext(Dispatchers.IO) { AppCore.await().forwardingStatus(id) }
                if (phase is ForwardingPhase.Idle && writeSeq == seq) show(value, id, "trigger" to trigger)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Throwable) {
            // The core failed to start: logged there.
        }
    }

    // Outlives the sheet: closing it mid-way would drop Rust's call between edge requests, leaving
    // an address made on the edge but not saved here (or not tied to the student), or half removed.

    /** Makes or joins the address; runs on after the sheet closes. */
    fun setUp() {
        AppScope.launch { run(ForwardingOp.SETUP) { id -> AppCore.await().setUpForwarding(id) }?.let { Settings.otpSource = OtpSource.FORWARDING } }
    }

    /**
     * Pulls the latest forwarded mail. A [quiet] one (the sheet watching the inbox) is skipped
     * while an action runs, doesn't mark the sheet busy (so its buttons don't flicker on each
     * check) and shows no toasts.
     */
    suspend fun check(quiet: Boolean = false) {
        if (quiet) return poll()
        val before = status?.lastMailAt()
        val after = run(ForwardingOp.CHECK) { id -> AppCore.await().checkForwarding(id) } ?: return
        if (after is Forwarding.Waiting && after.lastMailAt == before) {
            note("Nothing yet", "No mail has reached your address in the last 5 minutes. Gmail can take a minute.")
        }
    }

    /** Marks setup done once Gmail's confirmation arrived; no network. */
    fun markDone() {
        AppScope.launch { write(ForwardingOp.MARK_DONE) { id -> AppCore.await().markForwardingDone(id) } }
    }

    /** The student opened Gmail's confirm link: the sheet moves on to the filter. No network. */
    fun openedConfirm() {
        AppScope.launch { write(ForwardingOp.CONFIRM) { id -> AppCore.await().openedForwardingConfirm(id) } }
    }

    /** Sets the shown Gmail confirmation aside (another Gmail asked, say). No network. */
    fun ignoreConfirm() {
        AppScope.launch { write(ForwardingOp.IGNORE_CONFIRM) { id -> AppCore.await().ignoreForwardingConfirm(id) } }
    }

    /** Hides the typed-OTP hint until another OTP is typed. No network. */
    fun dismissHint() {
        AppScope.launch { write(ForwardingOp.DISMISS) { id -> AppCore.await().dismissForwardingHint(id) } }
    }

    /** Takes this phone off the address; runs on after the sheet closes. */
    fun turnOff() {
        AppScope.launch {
            run(ForwardingOp.TURN_OFF) { id ->
                AppCore.await().turnOffForwarding(id)
                AppCore.await().forwardingStatus(id)
            }
        }
    }

    /** Deletes the address for every phone on it; runs on after the sheet closes. */
    fun deleteEverywhere() {
        AppScope.launch {
            run(ForwardingOp.DELETE) { id ->
                AppCore.await().deleteForwardingEverywhere(id)
                AppCore.await().forwardingStatus(id)
            }
        }
    }

    private suspend fun poll(): Unit = withContext(Dispatchers.Main.immediate) {
        if (phase is ForwardingPhase.Busy || !calls.tryLock()) return@withContext
        val seq = writeSeq
        var flowId = ""
        var reread = false
        try {
            flow("forwarding.check") { id ->
                flowId = id
                val value = withContext(Dispatchers.IO) { AppCore.await().checkForwarding(id) }
                // An action started meanwhile waits for this call, then shows its own result;
                // a local write landed meanwhile needs the merged status reread instead of this older one.
                if (phase is ForwardingPhase.Idle) {
                    if (writeSeq == seq) show(value, id, "action" to ForwardingOp.CHECK.tag()) else reread = true
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Log.warn("ui.forwarding", "check failed: ${e::class.simpleName}", flowId)
            askedOtp(e)
            reread = true
        } finally {
            calls.unlock()
        }
        if (reread) load("after_check")
    }

    /** A note for the sheet (and a toast for when it's closed). */
    internal fun note(title: String, message: String) {
        feedback = ForwardingFeedback.Note(title, message)
        showToast(title, message)
    }

    /** A failure for the sheet (and a toast for when it's closed). */
    internal fun failed(title: String, message: String) {
        feedback = ForwardingFeedback.Failed(title, message)
        showToast(title, message)
    }

    /**
     * Local [op] as flow `forwarding.<tag>`: never dropped or queued behind [calls], as Rust orders
     * it with the network calls itself.
     */
    private suspend fun write(op: ForwardingOp, call: suspend (String) -> Forwarding): Unit = withContext(Dispatchers.Main.immediate) {
        var flowId = ""
        try {
            writes.withLock {
                flow("forwarding.${op.tag()}") { id ->
                    flowId = id
                    val value = withContext(Dispatchers.IO) { call(id) }
                    writeSeq++
                    show(value, id, "action" to op.tag())
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Log.warn("ui.forwarding", "${op.tag()} failed: ${e::class.simpleName}", flowId)
            problem(e).let { failed(it.first, it.second) }
            load("after_${op.tag()}")
        }
    }

    /** [op] as flow `forwarding.<tag>`, after any quiet check; a failure is a toast, and the status is read again. */
    private suspend fun run(op: ForwardingOp, call: suspend (String) -> Forwarding): Forwarding? = withContext(Dispatchers.Main.immediate) {
        phase = phase.start(op) ?: return@withContext null
        feedback = null
        val seq = writeSeq
        report()
        var flowId = ""
        var broke = false
        val value = try {
            calls.withLock {
                flow("forwarding.${op.tag()}") { id ->
                    flowId = id
                    withContext(Dispatchers.IO) { call(id) }.also {
                        if (writeSeq == seq) show(it, id, "action" to op.tag())
                    }
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            Log.warn("ui.forwarding", "${op.tag()} failed: ${e::class.simpleName}", flowId)
            askedOtp(e)
            problem(e).let { failed(it.first, it.second) }
            broke = true
            null
        } finally {
            phase = phase.finish()
            report()
        }
        val wroteDuring = writeSeq != seq
        if (broke || wroteDuring) load("after_${op.tag()}")
        value?.let { if (wroteDuring) status ?: it else it }
    }

    private fun show(value: Forwarding, flow: String, vararg extra: Pair<String, String>) {
        phase = phase.shown(value)
        val (state, fields) = when (value) {
            is Forwarding.Off -> "off" to mapOf()
            is Forwarding.Waiting -> "waiting" to mapOf("confirmation" to "${value.confirmation != null}", "last_mail_at" to "${value.lastMailAt}")
            is Forwarding.On -> "on" to mapOf("confirmation" to "${value.confirmation != null}", "last_mail_at" to "${value.lastMailAt}", "last_otp_at" to "${value.lastOtpAt}")
        }
        Log.info("ui.forwarding", state, flow, fields + extra)
        report()
    }

    private fun report() {
        val s = status
        StateRegistry.report(
            "forwarding",
            mapOf(
                "state" to s?.let { it::class.simpleName?.uppercase() },
                "hasAddress" to (s != null && s !is Forwarding.Off),
                "confirmation" to ((s as? Forwarding.Waiting)?.confirmation != null || (s as? Forwarding.On)?.confirmation != null),
                "lastMailAt" to s?.lastMailAt(),
                "lastOtpAt" to (s as? Forwarding.On)?.lastOtpAt,
                "busy" to busy?.tag(),
            ),
        )
    }

    private fun problem(e: Throwable): Pair<String, String> = when (e) {
        is CoreException.Offline -> "Couldn't reach the server" to "Check your connection and try again."
        is CoreException.OtpRequired -> "Verify your sign-in" to "VTOP wants the OTP first; enter it, then try again."
        is CoreException.NotSignedIn -> "Sign-in needed" to "Sign in to VTOP, then try again."
        is CoreException.ConsentDenied -> "Not set up yet" to "The server doesn't know this phone yet. Try again while signed in to VTOP."
        is CoreException.RegnoNotShared -> "Not shared" to "Mail forwarding needs your registration number on the vitapmate server."
        is CoreException.VtopUnavailable -> "VTOP is down" to "Try again in a few minutes."
        is CoreException.ForwardingOff -> "Mail forwarding is off" to e.reason
        is CoreException.Other -> "Mail forwarding" to e.reason
        else -> "Something went wrong" to "Try again; if it keeps happening, share the log from the Inspector."
    }
}
