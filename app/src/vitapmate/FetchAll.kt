package vitapmate

import androidx.compose.runtime.*
import vitapmate.data.AppStore
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.OtpPrompt
import vitapmate.data.attempt
import vitapmate.data.enforceStoreCap
import vitapmate.data.isRunning
import vitapmate.core.SyncKind
import vitapmate.core.SyncOutcome
import vitapmate.observability.flow

/**
 * More → Fetch all: every VTOP page fetched now, in the foreground (`Core.sync`, Fetch all).
 * Rust deduplicates concurrent runs under `RunKey.FetchAll` and reports [running] via
 * [AppStore]; when VTOP asks for the OTP, the usual prompt opens (auto-fill fills it when set
 * up) and the run goes on once the code is accepted, or stops if the prompt is dismissed. [status]
 * is the row's subtitle. Flow `sync.all`.
 */
object FetchAll {
    val running: Boolean get() = AppStore.view.fetchAllRunning

    var status by mutableStateOf<String?>(null)
        private set

    fun start() {
        if (!running) status = "Starting…"
        AppScope.launch {
            val follow = launch {
                AppStore.flow.map { view -> view.activity.lastOrNull { it.isRunning && it.label.startsWith(LABEL) }?.label }.distinctUntilChanged().combine(OtpPrompt.challenge) { label, otp ->
                    if (otp != null) "Waiting for your OTP…" else label?.let { "Updating ${it.substringAfter(": ").replace('_', ' ')}…" }
                }.collect { text -> text?.let { status = it } }
            }
            val result = attempt { flow("sync.all") { f -> AppCore.await().sync(f, SyncKind.FETCH_ALL, null) } }.getOrNull()
            follow.cancel()
            status = when (result?.outcome) {
                SyncOutcome.DONE -> if (result.failed == 0u) "Updated ${result.fetched} pages" else "Updated ${result.fetched} pages (${result.failed} couldn't load)"
                SyncOutcome.STOPPED_AT_OTP -> "Stopped because the OTP wasn't entered"
                SyncOutcome.REJECTED -> "Stopped — VTOP didn't accept your password"
                SyncOutcome.FAILED, null -> "Couldn't refresh right now. Try again."
                SyncOutcome.CANCELLED -> null
            }
            flow("store.after_fetch_all") { enforceStoreCap(it) }
        }
    }

    private const val LABEL = "Fetch all"
}
