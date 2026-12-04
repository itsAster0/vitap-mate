package vitapmate.observability

import android.content.Context
import java.io.File
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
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
import vitapmate.domain.Run
import vitapmate.data.OtpPrompt

/**
 * The Inspector's and Activity's data: Rust's [LogView] over the app's log files
 * (`cache/logs/app.jsonl` + `.1`, Kotlin and Rust lines), tailed while collected.
 */
object Inspector {
    private lateinit var cache: File

    /** When this process attached (epoch ms): flows older without an end were cut off. */
    var startedAt = 0L
        private set

    /** The cache folder the logs and the saved Activity history live in. */
    val cacheDir: String get() = cache.path

    /** Called by `AppCore.start`. */
    internal fun attach(context: Context) {
        cache = context.cacheDir
        startedAt = System.currentTimeMillis()
    }

    /** [read] of the last [max] lines, again (polling every 500 ms on IO) whenever lines are appended. */
    fun <T> tail(max: Int = 2000, read: (LogView) -> T): Flow<T> = flow {
        LogView(cache.path, max.toUInt()).use { view ->
            while (true) {
                if (view.poll()) emit(read(view))
                delay(500.milliseconds)
            }
        }
    }.flowOn(Dispatchers.IO)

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
    fun exportFile(): File {
        val logs = File(cache, "logs")
        val out = File(cache, "share/vitapmate-log.jsonl")
        out.parentFile?.mkdirs()
        out.outputStream().use { o ->
            for (name in listOf("app.jsonl.1", "app.jsonl")) File(logs, name).takeIf { it.exists() }?.inputStream()?.use { it.copyTo(o) }
        }
        Log.info("inspector", "log exported", fields = mapOf("bytes" to "${out.length()}"))
        return out
    }
}
