package vitapmate.data

import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.withContext
import vitapmate.observability.Log

/**
 * Process-wide scope on the main dispatcher for work that must outlive a screen or activity
 * (writes, page fetches, broadcast receivers, exit refreshes). Uses [SupervisorJob] so one
 * failure never cancels siblings, and logs uncaught errors.
 */
val AppScope: CoroutineScope = CoroutineScope(
    SupervisorJob() + Dispatchers.Main.immediate + CoroutineExceptionHandler { _, e ->
        Log.warn("app", "uncaught coroutine error: ${e::class.simpleName}", fields = mapOf("error" to e.toString().take(200)))
    },
)

/**
 * [block] (system-service calls, disk) on [Dispatchers.IO]: the main thread only draws. A failure
 * is logged as "[what] failed" and gives null, never a crash: OEM builds (Samsung One UI) block or
 * throw in calls that AOSP doesn't.
 */
suspend fun <T> offMain(src: String, what: String, flow: String? = null, block: suspend () -> T): T? =
    attempt { withContext(Dispatchers.IO) { block() } }
        .onFailure { Log.warn(src, "$what failed: ${it::class.simpleName}", flow, mapOf("error" to it.message.orEmpty().take(200))) }
        .getOrNull()
