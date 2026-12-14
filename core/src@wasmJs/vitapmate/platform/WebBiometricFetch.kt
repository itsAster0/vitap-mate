package vitapmate.platform

import vitapmate.platform.IoDispatcher
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.BiometricProgress
import vitapmate.core.BiometricRun
import vitapmate.core.BiometricRunEnd
import vitapmate.core.biometricBackoffSecs
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.flow

private const val MAX_DOUBLINGS = 10

/**
 * Wrapped's campus times on web, started only by the student's Fetch: runs Rust's
 * [vitapmate.core.Core.biometricRun] batches sequentially while the tab stays open. A second start
 * for the same semester joins the first. Flow `wrapped.biometric`.
 */
internal object WebBiometricFetch : PlatformBiometricFetch {
    private val states = MutableStateFlow<Map<String, BiometricFetchState>>(emptyMap())
    private val active = newThreadSafeSet<String>()

    override fun state(semester: String): Flow<BiometricFetchState?> =
        states.map { it[semester] }.distinctUntilChanged()

    override fun start(semester: String, days: List<Int>) {
        if (!active.add(semester)) return
        show(semester, 0, days.size, enqueued = true)
        AppScope.launch {
            try {
                attempt { runAll(semester, days.size) }.onFailure {
                    Log.warn("wrapped", "campus times failed: ${it::class.simpleName}")
                    show(semester, 0, days.size, failed = true)
                }
            } finally {
                active.remove(semester)
            }
        }
    }

    private suspend fun runAll(semester: String, days: Int) {
        var total = days
        var tries = 0
        while (true) {
            val end = run(semester, total, tries)
            val done = end.done.toInt()
            total = end.total.toInt()
            val waitSecs = when (val outcome = end.outcome) {
                BiometricRun.Done -> return show(semester, done, total, succeeded = true)
                BiometricRun.SignIn, BiometricRun.GiveUp -> return show(semester, done, total, failed = true)
                is BiometricRun.Rerun -> {
                    tries = 0
                    outcome.delaySecs.toLong()
                }
                BiometricRun.Retry -> biometricBackoffSecs().toLong() shl (tries++).coerceAtMost(MAX_DOUBLINGS)
            }
            show(semester, done, total, enqueued = true)
            delay(waitSecs * 1000)
        }
    }

    private suspend fun run(semester: String, total: Int, tries: Int): BiometricRunEnd = flow("wrapped.biometric") { f ->
        show(semester, 0, total, running = true)
        val progress = object : BiometricProgress {
            override fun onProgress(done: UInt, total: UInt) =
                show(semester, done.toInt(), total.toInt(), running = true)
        }
        withContext(IoDispatcher) {
            AppCore.await().biometricRun(f, semester, total.toUInt(), tries.toUInt(), progress)
        }
    }

    private fun show(
        semester: String,
        done: Int,
        total: Int,
        running: Boolean = false,
        enqueued: Boolean = false,
        succeeded: Boolean = false,
        failed: Boolean = false,
    ) = states.update {
        it + (semester to BiometricFetchState(running, enqueued, succeeded, failed, done, total))
    }
}
