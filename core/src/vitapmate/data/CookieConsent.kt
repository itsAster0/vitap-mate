package vitapmate.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.domain.ConsentAnswer
import vitapmate.domain.ConsentAsk
import vitapmate.domain.CookieAnswer
import vitapmate.domain.CookieKind
import vitapmate.domain.CookiePayload

/**
 * Rust's cookie consent dialog (`consent.rs`), from [AppStore]: Rust owns pending prompts,
 * coalescing, timeouts and app-left cancellation.
 */
object CookieConsent {
    data class Request(
        val id: ULong,
        val flow: String,
        val kind: CookieKind,
        val payload: CookiePayload,
        val action: String,
        val server: String,
    )

    /** The active cookie dialog (at most one); Compose state. */
    val pending: List<Request>
        get() = when (val ask = AppStore.view.consent) {
            is ConsentAsk.Cookie -> listOf(Request(ask.id, ask.flow, ask.kind, ask.payload, ask.action, ask.server))
            else -> emptyList()
        }

    /** Sends the student's answer (or Cancel) to Rust. */
    fun answer(request: Request, answer: CookieAnswer) {
        val mapped = when (answer) {
            is CookieAnswer.Allow -> if (answer.remember) ConsentAnswer.DONT_ASK_AGAIN else ConsentAnswer.SEND
            CookieAnswer.Deny -> ConsentAnswer.CANCEL
        }
        AppScope.launch {
            attempt { withContext(Dispatchers.IO) { AppCore.await().consentAnswer(request.flow, request.id, mapped) } }
        }
    }
}
