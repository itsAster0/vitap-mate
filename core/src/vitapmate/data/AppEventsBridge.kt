package vitapmate.data

import android.os.Handler
import android.os.Looper
import vitapmate.core.AppEvents
import vitapmate.domain.HandoverStatus
import vitapmate.observability.Unattended

/** Rust's events that are no state ([AppStore] has that). They arrive on Rust's threads, so each hops to the main thread first. */
object AppEventsBridge : AppEvents {
    private val main by lazy { Handler(Looper.getMainLooper()) }

    override fun onBackgroundProblem(problem: Problem) {
        main.post { if (problem.toasts) BackgroundProblems.shown.tryEmit(problem) }
    }

    override fun onHandoverStatus(flow: String, requestId: String, status: HandoverStatus) {
        HandoverConsent.onStatus(requestId, status)
    }

    override fun isFlowUnattended(flow: String): Boolean = flow in Unattended.ids
}
