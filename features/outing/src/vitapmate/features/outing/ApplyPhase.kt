package vitapmate.features.outing

import androidx.compose.runtime.saveable.Saver
import vitapmate.core.OutingResult

internal sealed interface ApplyPhase {
    data class Editing(val failure: String? = null) : ApplyPhase

    data object Confirming : ApplyPhase

    data object Sending : ApplyPhase

    data class Sent(val result: OutingResult) : ApplyPhase

    companion object {
        /** Only a failure outlives a recreated sheet: an open confirm, a send in flight or its check don't. */
        val Saver: Saver<ApplyPhase, String> = Saver({ (it as? Editing)?.failure }, ::Editing)
    }
}
