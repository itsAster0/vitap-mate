package vitapmate.data

import androidx.compose.runtime.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.platform.AtomicFlag
import vitapmate.platform.AtomicRef
import vitapmate.platform.postMain

/**
 * Whether the app is on screen, and how often it came back (open pages then refresh if old).
 * Rust counts the comebacks ([vitapmate.core.Core.appShown]); [resumes] mirrors its count.
 */
object Foreground {
    var resumes by mutableIntStateOf(0)
        private set
    /**
     * Activities started and not stopped: a new MainActivity can start before the old one stops.
     * Kept for synchronous reads in `PushService` (before `AppCore.start` on background FCM wake),
     * `Push.follow`, and `LiveWake`; Rust owns consent cancellation, live-watch pause/resume and
     * the open-app sweep via [vitapmate.core.Core.appShown].
     */
    private val started = AtomicRef(0)
    val shown get() = started.get() > 0
    private val shownNow = MutableStateFlow(false)

    val shownFlow: StateFlow<Boolean> = shownNow

    /** Ordered channel drained by one IO coroutine, so Rust hears starts and stops in order without a dedicated thread. */
    private val events = Channel<Boolean>(Channel.UNLIMITED)
    private val draining = AtomicFlag(false)

    fun started() {
        started.set(started.get() + 1)
        shownNow.value = true
        tell(true)
    }

    fun stopped() {
        started.set((started.get() - 1).coerceAtLeast(0))
        shownNow.value = shown
        tell(false)
    }

    private fun tell(on: Boolean) {
        events.trySend(on)
        if (draining.compareAndSet(false, true)) {
            AppScope.launch(Dispatchers.IO) {
                for (shown in events) {
                    runCatching { flow("app.shown") { f -> AppCore.await().run { appShown(f, shown); resumes() } } }
                        .onSuccess { n -> postMain { resumes = n.toInt() } }
                        .onFailure { Log.warn("app", "app_shown not told: ${it::class.simpleName}") }
                }
            }
        }
    }
}
