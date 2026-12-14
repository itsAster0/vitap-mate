@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.platform

import kotlin.js.ExperimentalWasmJsInterop
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import vitapmate.host.WEB_CACHE_DIR
import vitapmate.host.WEB_FILES_DIR
import vitapmate.host.WebIndexedDb

actual val IoDispatcher: CoroutineDispatcher get() = Dispatchers.Default

actual abstract class PlatformContext private constructor()

internal actual val PlatformContext.filesPath: String get() = filesDir

/** Virtual files and cache roots inside [WebIndexedDb]. */
internal val filesDir: String = WEB_FILES_DIR
internal val cacheDir: String = WEB_CACHE_DIR

actual fun isMainThread(): Boolean = true

actual fun postMain(block: () -> Unit) = jsPostMicrotask(block)

actual fun nowMs(): Long = jsDateNow().toLong()

actual fun nanoTime(): Long = (jsPerformanceNow() * 1_000_000.0).toLong()

/** JS `getTimezoneOffset()` returns UTC minus local in minutes (e.g. `-330` for IST `+05:30`). */
actual fun localOffsetMs(ms: Long): Long = -jsTimezoneOffsetMinutes(ms.toDouble()).toLong() * 60_000L

actual fun localZoneShortName(ms: Long): String = jsTimeZoneShortName(ms.toDouble())

actual fun is24HourClock(): Boolean = jsIs24HourClock()

actual fun platformClockShiftMin(): Long = 0L

actual fun <T> traceSync(label: String, block: () -> T): T = block()

actual suspend fun <T> traceAsyncSection(label: String, cookie: Int, block: suspend () -> T): T = block()

actual fun platformLogFallback(level: String, src: String, msg: String) =
    jsConsoleLog(level, "[vitapmate] $level $src: $msg")

private var uncaughtInstalled = false

actual fun installUncaughtHandler(onCrash: (threadName: String, error: Throwable) -> Unit) {
    if (uncaughtInstalled) return
    uncaughtInstalled = true
    jsInstallGlobalErrorHandlers { message ->
        onCrash("main", RuntimeException(message))
    }
}

actual fun Throwable.isMissingPlatformApi(): Boolean = false

/** JS/Wasm executes on a single thread; plain LinkedHash collections are safe and deterministic. */
actual fun <T> newThreadSafeSet(): MutableSet<T> = LinkedHashSet()

actual fun <K, V> newThreadSafeMap(): MutableMap<K, V> = LinkedHashMap()

actual class PlatformLock actual constructor()

actual fun <T> withPlatformLock(lock: PlatformLock, block: () -> T): T = block()

actual fun deleteFileIfExists(path: String): Boolean = WebIndexedDb.deleteSync(path)

actual fun fileExists(path: String): Boolean = WebIndexedDb.existsSync(path)

actual fun readFileBytes(path: String): ByteArray? = WebIndexedDb.readSync(path)

actual fun writeFileBytes(path: String, bytes: ByteArray) = WebIndexedDb.writeSync(path, bytes)

@Suppress("UnusedParameter")
private fun jsPostMicrotask(block: () -> Unit): Unit = js(
    """
    {
      if (typeof queueMicrotask === 'function') {
        queueMicrotask(block);
      } else {
        setTimeout(block, 0);
      }
    }
    """,
)

private fun jsDateNow(): Double = js("Date.now()")

private fun jsPerformanceNow(): Double =
    js("(typeof performance !== 'undefined' && typeof performance.now === 'function') ? performance.now() : Date.now()")

@Suppress("UnusedParameter")
private fun jsTimezoneOffsetMinutes(ms: Double): Int = js("new Date(ms).getTimezoneOffset() | 0")

@Suppress("UnusedParameter")
private fun jsTimeZoneShortName(ms: Double): String = js(
    """
    (() => {
      try {
        const parts = new Intl.DateTimeFormat(undefined, { timeZoneName: 'short' }).formatToParts(new Date(ms));
        const tz = parts.find(p => p.type === 'timeZoneName');
        if (tz && tz.value) return tz.value;
        return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
      } catch (_) {
        return 'UTC';
      }
    })()
    """,
)

private fun jsIs24HourClock(): Boolean = js(
    """
    (() => {
      try {
        const fmt = new Intl.DateTimeFormat(undefined, { hour: 'numeric' });
        const hour12 = fmt.resolvedOptions().hour12;
        if (typeof hour12 === 'boolean') return !hour12;
        return fmt.formatToParts(new Date(2026, 0, 1, 15, 0)).every(p => p.type !== 'dayPeriod');
      } catch (_) {
        return false;
      }
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsConsoleLog(level: String, line: String): Unit = js(
    """
    {
      if (typeof console !== 'undefined') {
        if (level === 'error' && console.error) console.error(line);
        else if (level === 'warn' && console.warn) console.warn(line);
        else if (level === 'info' && console.info) console.info(line);
        else if (console.debug) console.debug(line);
        else if (console.log) console.log(line);
      }
    }
    """,
)

@Suppress("UnusedParameter")
private fun jsInstallGlobalErrorHandlers(onError: (String) -> Unit): Unit = js(
    """
    {
      if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
        window.addEventListener('error', (e) => {
          const msg = (e && e.message) ? String(e.message) : 'uncaught error';
          onError(msg);
        });
        window.addEventListener('unhandledrejection', (e) => {
          const reason = e ? e.reason : null;
          const msg = (reason && typeof reason === 'object' && reason.message)
            ? String(reason.message)
            : String(reason ?? 'unhandled rejection');
          onError(msg);
        });
      }
    }
    """,
)
