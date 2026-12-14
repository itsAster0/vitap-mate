package vitapmate.observability

import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import vitapmate.platform.IoDispatcher
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import vitapmate.core.LogView
import vitapmate.core.Run
import vitapmate.data.OtpPrompt
import vitapmate.platform.nowMs
import vitapmate.platform.readFileBytes
import vitapmate.platform.writeFileBytes

/**
 * The Inspector's and Activity's data: Rust's [LogView] over the app's log files
 * (`cache/logs/app.jsonl` + `.1`, Kotlin and Rust lines), tailed while collected.
 */
object Inspector {
    /** When this process attached (epoch ms): flows older without an end were cut off. */
    var startedAt = 0L
        private set

    /** The cache folder the logs and the saved Activity history live in. */
    lateinit var cacheDir: String
        private set

    internal fun attach(cacheDir: String) {
        this.cacheDir = cacheDir
        startedAt = nowMs()
    }

    /** [read] of the last [max] lines, again (polling every 500 ms on IO) whenever lines are appended. */
    fun <T> tail(max: Int = 2000, read: (LogView) -> T): Flow<T> = flow {
        LogView(cacheDir, max.toUInt()).use { view ->
            while (true) {
                if (view.poll()) emit(read(view))
                delay(500.milliseconds)
            }
        }
    }.flowOn(IoDispatcher)

    /** Runs in the last [max] lines (and the saved ones when [older]), newest first, with the OTP prompt's state. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private fun runs(max: Int, older: Boolean): Flow<List<Run>> =
        OtpPrompt.challenge.map { it != null }.distinctUntilChanged()
            .flatMapLatest { pending -> tail(max) { it.runs(startedAt, pending, older) } }

    // Kept a minute after the last viewer leaves, so the sheet opens again at once.
    private val shared = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    /** This process's runs, from the last 2000 lines; null until first read. */
    val recentRuns: StateFlow<List<Run>?> by lazy { runs(2000, older = false).stateIn(shared, SharingStarted.WhileSubscribed(60_000), null) }

    /** Every run both log files and the saved history hold, across app restarts; null until first read. */
    val allRuns: StateFlow<List<Run>?> by lazy { runs(Int.MAX_VALUE, older = true).stateIn(shared, SharingStarted.WhileSubscribed(60_000), null) }

    /**
     * Both log files in one, oldest first, at `<cacheDir>/share/vitapmate-log.jsonl`, for a share
     * sheet (FileProvider path `cache/share`). Blocking: call off the main thread.
     */
    fun exportFile(): Exported {
        val logs = listOf("app.jsonl.1", "app.jsonl").mapNotNull { readFileBytes("$cacheDir/logs/$it") }
        val out = Exported("$cacheDir/share/vitapmate-log.jsonl")
        writeFileBytes(out.path, logs.fold(ByteArray(0), ByteArray::plus))
        Log.info("inspector", "log exported", fields = mapOf("bytes" to "${logs.sumOf { it.size }}"))
        return out
    }

    class Exported(val path: String)
}
