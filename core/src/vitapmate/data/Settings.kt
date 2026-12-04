package vitapmate.data

import android.content.Context
import android.os.Looper
import androidx.core.content.edit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.PrefValue
import vitapmate.core.SettingChange
import vitapmate.core.SettingsStore
import vitapmate.core.legacyPrefKeys
import vitapmate.core.settingsPrefKeys
import vitapmate.core.tunables
import vitapmate.observability.Log
import vitapmate.core.Settings as RustSettings

/**
 * App settings, read from the shell ([AppStore]) as Compose state via [current]; every write goes
 * through [set] / [apply] to Rust's [SettingsStore] (`files/settings.json`), serialized off the
 * main thread.
 */
object Settings {
    @Volatile private var store: SettingsStore? = null
    private val storeReady = CompletableDeferred<SettingsStore>()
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
        store?.let { AppStore.settings(it.get()) }
    }

    /** Enqueues [change] for Rust's [SettingsStore] in FIFO order off the main thread. */
    fun set(change: SettingChange) {
        writerScope.launch { writeChange(change) }
    }

    /** Applies [change] to Rust's [SettingsStore] off the main thread and suspends until written. */
    suspend fun apply(change: SettingChange) {
        withContext(writerDispatcher) { writeChange(change) }
    }

    private suspend fun writeChange(change: SettingChange) {
        val s = store ?: storeReady.await()
        runCatching { s.set(change) }
            .onSuccess { AppStore.settings(it) }
            .onFailure { Log.warn("settings", "write failed: ${it::class.simpleName}") }
    }

    /**
     * Opens Rust's [SettingsStore] synchronously and imports legacy SharedPreferences once if
     * `settings.json` does not exist yet. Safe from any thread; later calls do nothing.
     */
    @Synchronized
    fun load(context: Context) {
        if (store != null) return
        val app = context.applicationContext
        val s = SettingsStore(app.filesDir.path)
        if (s.needsImport()) {
            val p = app.getSharedPreferences("settings", Context.MODE_PRIVATE)
            val old = app.getSharedPreferences("sync", Context.MODE_PRIVATE)
            val map = buildMap<String, PrefValue> {
                p.all.forEach { (key, raw) -> toPrefValue(raw)?.let { put(key, it) } }
                if (old.contains("otp_misses")) {
                    put("settings_sync_otp_misses", PrefValue.Int(old.getInt("otp_misses", 0)))
                }
            }
            runCatching { s.import(map) }
                .onSuccess { imported ->
                    AppStore.boot(imported)
                    // Clear only keys owned by Settings so other screens sharing "settings" prefs keep theirs.
                    val ownedKeys = settingsPrefKeys()
                    p.edit { ownedKeys.forEach(::remove) }
                    if (old.contains("otp_misses")) old.edit { remove("otp_misses") }
                }
                .onFailure { e ->
                    Log.warn("settings", "import failed: ${e::class.simpleName}")
                    AppStore.boot(s.get())
                }
        } else {
            AppStore.boot(s.get())
        }
        importLegacy(app, s)
        // Set last: once [store] is visible, every value has been read.
        store = s
        storeReady.complete(s)
    }

    /** Values older versions kept in other SharedPreferences ([legacyPrefKeys]): to Rust once, then removed. */
    private fun importLegacy(app: Context, s: SettingsStore) {
        val found = legacyPrefKeys().mapNotNull { key ->
            val (file, name) = key.split('/', limit = 2)
            toPrefValue(app.getSharedPreferences(file, Context.MODE_PRIVATE).all[name])?.let { key to it }
        }.toMap()
        if (found.isEmpty()) return
        runCatching { s.importLegacy(found) }
            .onSuccess { imported ->
                AppStore.boot(imported)
                found.keys.groupBy({ it.substringBefore('/') }, { it.substringAfter('/') }).forEach { (file, names) ->
                    app.getSharedPreferences(file, Context.MODE_PRIVATE).edit { names.forEach(::remove) }
                }
            }
            .onFailure { Log.warn("settings", "legacy import failed: ${it::class.simpleName}") }
    }

    /** Every value, for the state dump. */
    fun snapshot(): Map<String, Any?> = current.let { s ->
        mapOf(
            "calculatedInsights" to s.calculatedInsights,
            "showSkipAdvice" to s.showSkipAdvice,
            "themeMode" to s.themeMode.name.lowercase().replaceFirstChar { it.uppercase() },
            "timetableView" to s.timetableView.name.lowercase().replaceFirstChar { it.uppercase() },
            "colors" to s.colorChoice,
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
            "syncPaused" to (AppStore.view.syncPaused != null),
            "notifyOff" to s.notifyOff.map { it.name.lowercase() }.sorted(),
            "autoRefresh" to s.autoRefresh,
            "haptics" to s.haptics,
            "showBackgroundErrors" to s.showBackgroundErrors,
            "inspectTraffic" to s.inspectTraffic,
            "httpEngine" to s.httpEngine,
        ) + tunables().associate { it.prefKey to s.tunable(it.key) }
    }
}

private fun toPrefValue(raw: Any?): PrefValue? = when (raw) {
    is Boolean -> PrefValue.Bool(raw)
    is Int -> PrefValue.Int(raw)
    is Long -> PrefValue.Long(raw)
    is Float -> PrefValue.Float(raw)
    is String -> PrefValue.Str(raw)
    is Set<*> -> PrefValue.StrSet(raw.filterIsInstance<String>())
    else -> null
}
