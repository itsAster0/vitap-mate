package vitapmate.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.ConsentAnswer
import vitapmate.core.HandoverAsk
import vitapmate.core.HandoverStatus
import vitapmate.core.KeyKind

/**
 * Answers to Rust's consent prompts ([AppStore.view.consent]: cookie, registration number and
 * connected-app handover) and the handover status stream for notifications. Rust owns pending
 * prompts, phases, coalescing, timeouts and app-left cancellation.
 */
object Consent {
    private val statusFlow = MutableSharedFlow<Pair<String, HandoverStatus>>(extraBufferCapacity = 16)

    val handoverStatuses: SharedFlow<Pair<String, HandoverStatus>> = statusFlow.asSharedFlow()

    internal fun onHandoverStatus(requestId: String, status: HandoverStatus) {
        statusFlow.tryEmit(requestId to status)
    }

    fun answer(flow: String, id: ULong, answer: ConsentAnswer) {
        AppScope.launch {
            attempt { withContext(Dispatchers.IO) { AppCore.await().consentAnswer(flow, id, answer) } }
        }
    }
}

val HandoverAsk.who: String get() = asker?.keyLabel ?: "A connected app"

val HandoverAsk.byAiApp: Boolean get() = asker?.via == KeyKind.MCP
