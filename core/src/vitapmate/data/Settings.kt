package vitapmate.data

import android.content.Context
import android.os.Looper
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.SettingChange
import vitapmate.core.SettingsStore
import vitapmate.core.tunables
import vitapmate.observability.Log
import vitapmate.core.Settings as RustSettings

/**
 * App settings, read from the shell ([AppStore]) as Compose state via [current]; every write goes
 * through [set] / [apply] to Rust's [SettingsStore] (`files/settings.json`), serialized off the
 * main thread.
 */
object Settings {
    private val gate = LoadGate<SettingsStore>()
    private val writerDispatcher = Dispatchers.IO.limitedParallelism(1)
    private val writerScope = CoroutineScope(SupervisorJob() + writerDispatcher)
    private val mainLooper: Looper? by lazy { runCatching { Looper.getMainLooper() }.getOrNull() }

    const val WALLPAPER = "wallpaper"

    /**
     * The current settings snapshot: Compose state on the main thread, and the latest synchronized
     * flow value off the main thread so background workers never observe a stale post.
     */
    val current: RustSettings
        get() = if (mainLooper != null && Looper.myLooper() == mainLooper) AppStore.view.settings else AppStore.flow.value.settings

    /** Reads Rust's settings now, for a caller that needs a change Rust made itself before its push lands. */
    fun refresh() {
        gate.getOrNull()?.let { AppStore.settings(it.get()) }
    }

    fun set(change: SettingChange) {
        writerScope.launch { writeChange(change) }
    }

    suspend fun apply(change: SettingChange) {
        withContext(writerDispatcher) { writeChange(change) }
    }

    private suspend fun writeChange(change: SettingChange) {
        val s = attempt { gate.await() }
            .onFailure { Log.warn("settings", "write skipped, load failed: ${it::class.simpleName}") }
            .getOrNull() ?: return
        runCatching { s.set(change) }
            .onSuccess { AppStore.settings(it) }
            .onFailure { Log.warn("settings", "write failed: ${it::class.simpleName}") }
    }

    suspend fun awaitLoaded() {
        gate.await()
    }

    suspend fun ensureLoaded(context: Context) {
        gate.ensureLoaded { openStore(context) }
    }

    /**
     * Opens Rust's [SettingsStore] synchronously. Safe from any thread; later calls do nothing.
     */
    fun load(context: Context) {
        gate.load { openStore(context) }
    }

    private fun openStore(context: Context): SettingsStore {
        val s = SettingsStore(context.applicationContext.filesDir.path)
        AppStore.boot(s.get())
        return s
    }

    fun snapshot(): Map<String, Any?> = AppStore.flow.value.let { view ->
        val s = view.settings
        mapOf(
            "calculatedInsights" to s.calculatedInsights,
            "showSkipAdvice" to s.showSkipAdvice,
            "themeMode" to s.themeMode.name.lowercase().replaceFirstChar { it.uppercase() },
            "timetableView" to s.timetableView.name.lowercase().replaceFirstChar { it.uppercase() },
            "colors" to s.colorChoice,
            "designConfig" to s.designConfig,
            "pureBlack" to s.pureBlack,
            "displaySize" to s.displaySize,
            "navTabs" to s.navTabs,
            "avatar" to (s.avatarPath != null),
            "backgroundSync" to s.backgroundSync,
            "liveUpdates" to s.liveUpdates,
            "classMode" to s.classMode,
            "assistant" to s.assistant,
            "calendarSync" to s.calendarSync,
            "syncHours" to s.syncHours,
            "syncPaused" to (view.syncPaused != null),
            "notifyOff" to s.notifyOff.map { it.name.lowercase() }.sorted(),
            "autoRefresh" to s.autoRefresh,
            "haptics" to s.haptics,
            "showBackgroundErrors" to s.showBackgroundErrors,
            "inspectTraffic" to s.inspectTraffic,
            "httpEngine" to s.httpEngine,
        ) + tunables().associate { it.prefKey to s.tunable(it.key) }
    }
}

/**
 * One-shot synchronized initialization gate: [load] runs the initializer once, publishing either the
 * loaded value or the failure to all [await] and [ensureLoaded] callers so none ever hang.
 */
internal class LoadGate<T : Any> {
    @Volatile private var value: T? = null
    private var failure: Throwable? = null
    private val ready = CompletableDeferred<T>()

    fun getOrNull(): T? = value

    suspend fun await(): T = value ?: ready.await()

    @Synchronized
    fun load(open: () -> T): T {
        value?.let { return it }
        failure?.let { throw it }
        return try {
            val loaded = open()
            // Publish value before completing ready so any resumed caller sees getOrNull() != null.
            value = loaded
            ready.complete(loaded)
            loaded
        } catch (e: Throwable) {
            failure = e
            ready.completeExceptionally(e)
            throw e
        }
    }

    suspend fun ensureLoaded(dispatcher: CoroutineDispatcher = Dispatchers.IO, open: () -> T): T {
        value?.let { return it }
        if (ready.isCompleted) return ready.await()
        return withContext(dispatcher) { load(open) }
    }
}
