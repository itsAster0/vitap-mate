package vitapmate.data

import androidx.compose.runtime.staticCompositionLocalOf
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import vitapmate.core.CoreError
import vitapmate.core.PageActivity
import vitapmate.core.problemToasts
import vitapmate.core.problemOf as rustProblemOf

sealed interface PageState<out T> {
    /**
     * Nothing to show yet (no cache; the first fetch runs). [waiting]: the fetch is queued behind
     * other pages ("Waiting for Attendance to finish"), set after a moment (Rust's page watch).
     */
    data class Loading(val waiting: String? = null) : PageState<Nothing>

    data class Ready<T>(val data: T, val updatedAt: Long, val activity: PageActivity = PageActivity.Idle) : PageState<T>

    data class Failed(val problem: Problem) : PageState<Nothing>
}

/**
 * What went wrong, in words for the student (Rust's `Problem`): title, message (says what to do),
 * and the flow it happened in. `userInitiated`: the student asked for the work (a pull, a button,
 * a retry, a submit); false for automatic work (auto refresh, the sweep), which toasts only with
 * [Settings.showBackgroundErrors] ([toasts]).
 */
typealias Problem = vitapmate.core.Problem

/**
 * SEMESTER_NEEDED: no semester picked yet; the app shows the picker instead of a toast.
 * CONSENT_DENIED: the student cancelled sending their VTOP cookie; no toast, only the problem view.
 */
typealias ProblemKind = vitapmate.core.ProblemKind

val Problem.toasts: Boolean get() = problemToasts(this, Settings.current.showBackgroundErrors)

/**
 * Failures of automatic work that has no screen of its own (calendar and exam-day refreshes, the
 * sweep): [report] passes them on as [toasts] allow; the app shows each as a toast.
 */
object BackgroundProblems {
    val shown = MutableSharedFlow<Problem>(extraBufferCapacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    fun report(e: Throwable, flow: String) {
        problemOf(e, flow).copy(userInitiated = false).takeIf { it.toasts }?.let { shown.tryEmit(it) }
    }
}

fun interface InspectorOpener {
    fun open(flow: String)
}

val LocalInspector = staticCompositionLocalOf { InspectorOpener {} }

fun askedOtp(e: Throwable): Boolean = e is CoreError.OtpRequired

/**
 * [block]'s value or failure, like `runCatching`, but a cancellation still cancels: a
 * cancelled coroutine has to stop, not count as a failed call. Inline, so [block] may suspend
 * and return from its caller.
 */
inline fun <T> attempt(block: () -> T): Result<T> = try {
    Result.success(block())
} catch (e: CancellationException) {
    throw e
} catch (e: Exception) {
    Result.failure(e)
}

inline fun <T> orNull(block: () -> T): T? = attempt(block).getOrNull()

/**
 * [cause] of a call to our server in [flow], as the Server and Connected apps screens get it
 * back, so their problem view's Details opens that flow.
 */
class ServerFailure(val flow: String, override val cause: Throwable) : Exception(cause) {
    val problem get() = problemOf(cause, flow, server = true)
}

/** Maps [e] to a [Problem]; [server] prevents server failures from blaming VTOP. */
fun problemOf(e: Throwable, flow: String, server: Boolean = false): Problem =
    (e as? CoreError)?.let { rustProblemOf(it, flow, server) }
        ?: Problem(ProblemKind.UNEXPECTED, "Something went wrong", UNEXPECTED, flow, retryable = true, userInitiated = true, scope = null)

private const val UNEXPECTED = "Please try again. If this keeps happening, tap Details to report it."
