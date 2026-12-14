package vitapmate.data

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import vitapmate.platform.IoDispatcher
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.withContext
import vitapmate.observability.Log
import vitapmate.platform.isMissingPlatformApi

/**
 * Process-wide scope on the main dispatcher for work that must outlive a screen or activity
 * (writes, page fetches, broadcast receivers, exit refreshes). Uses [SupervisorJob] so one
 * failure never cancels siblings, and logs uncaught errors.
 */
val AppScope: CoroutineScope by lazy {
    CoroutineScope(
        SupervisorJob() + Dispatchers.Main.immediate + CoroutineExceptionHandler { _, e ->
            Log.warn("app", "uncaught coroutine error: ${e::class.simpleName}", fields = mapOf("error" to e.toString().take(200)))
        },
    )
}

/**
 * [block] (system-service calls, disk) on [IoDispatcher]: the main thread only draws. A failure
 * is logged as "[what] failed" and gives null, never a crash: OEM builds (Samsung One UI) block,
 * throw, or omit flagged platform methods (`LinkageError`) in calls that AOSP doesn't.
 */
suspend fun <T> offMain(src: String, what: String, flow: String? = null, block: suspend () -> T): T? =
    try {
        withContext(IoDispatcher) { block() }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Throwable) {
        val missing = e.isMissingPlatformApi()
        if (e !is Exception && !missing) throw e
        Log.warn(src, "$what ${if (missing) "unavailable" else "failed"}: ${e::class.simpleName}", flow, mapOf("error" to e.message.orEmpty().take(200)))
        null
    }
