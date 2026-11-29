package vitapmate.data

import kotlinx.coroutines.launch

/** Rust's fetch queue: every VTOP request runs there, so they share its lanes, the page on screen first. */
object PageFetches {
    /** Cancels every run, waiting ones too, and forgets which succeeded (sign-out). */
    fun cancelAll() {
        AppScope.launch { attempt { coreFlow("fetch.cancel") { core, f -> core.cancelFetches(f) } } }
    }
}
