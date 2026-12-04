package vitapmate.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.domain.ConsentAnswer
import vitapmate.domain.ConsentAsk
import vitapmate.domain.RegnoAnswer

/**
 * Rust's "Share your registration number?" sheet (`regno.rs` / `consent.rs`), from [AppStore]:
 * Rust owns pending asks, timeouts and app-left dismissal.
 */
object RegnoConsent {
    data class Request(val id: ULong, val flow: String)

    /** The active registration-number sheet; Compose state. */
    val pending: Request?
        get() = when (val ask = AppStore.view.consent) {
            is ConsentAsk.Regno -> Request(ask.id, ask.flow)
            else -> null
        }

    /** Sends the student's answer (or Dismissed) to Rust. */
    fun answer(request: Request, answer: RegnoAnswer) {
        val mapped = when (answer) {
            RegnoAnswer.SHARE -> ConsentAnswer.SHARE
            RegnoAnswer.NOT_NOW -> ConsentAnswer.NOT_NOW
            RegnoAnswer.DISMISSED -> ConsentAnswer.CANCEL
        }
        AppScope.launch {
            attempt { withContext(Dispatchers.IO) { AppCore.await().consentAnswer(request.flow, request.id, mapped) } }
        }
    }
}
