package vitapmate.platform

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.text.format.DateFormat
import androidx.tracing.trace
import androidx.tracing.traceAsync
import java.io.File
import java.util.Date
import java.util.TimeZone
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers

actual val IoDispatcher: CoroutineDispatcher get() = Dispatchers.IO

@Volatile
private var runtimeAppContext: Context? = null

internal fun attachRuntimeContext(context: Context) {
    runtimeAppContext = context.applicationContext
}

actual typealias PlatformContext = Context

internal actual val PlatformContext.filesPath: String get() = applicationContext.filesDir.path

/** The application context, once [vitapmate.data.AppCore] starts. */
internal val appContext: Context get() = checkNotNull(runtimeAppContext) { "AppCore.start not called" }

private val mainLooper: Looper? by lazy { runCatching { Looper.getMainLooper() }.getOrNull() }
private val mainHandler: Handler? by lazy { mainLooper?.let(::Handler) }

actual fun isMainThread(): Boolean {
    val looper = mainLooper ?: return true
    return Looper.myLooper() == looper
}

actual fun postMain(block: () -> Unit) {
    val handler = mainHandler
    if (handler == null) block() else handler.post(block)
}

actual fun nowMs(): Long = System.currentTimeMillis()

actual fun nanoTime(): Long = System.nanoTime()

actual fun localOffsetMs(ms: Long): Long = TimeZone.getDefault().getOffset(ms).toLong()

actual fun localZoneShortName(ms: Long): String {
    val local = TimeZone.getDefault()
    return local.getDisplayName(local.inDaylightTime(Date(ms)), TimeZone.SHORT)
}

actual fun is24HourClock(): Boolean {
    val ctx = runtimeAppContext ?: return false
    return runCatching { DateFormat.is24HourFormat(ctx) }.getOrDefault(false)
}

actual fun platformClockShiftMin(): Long = runCatching {
    Class.forName("android.os.SystemProperties").getMethod("get", String::class.java, String::class.java)
        .invoke(null, "debug.vitapmate.clock_shift_min", "0") as String
}.getOrNull()?.trim()?.toLongOrNull() ?: 0L

actual fun <T> traceSync(label: String, block: () -> T): T = trace(label, block)

actual suspend fun <T> traceAsyncSection(label: String, cookie: Int, block: suspend () -> T): T =
    traceAsync(label, cookie, block)

actual fun platformLogFallback(level: String, src: String, msg: String) {
    runCatching { android.util.Log.println(android.util.Log.WARN, "vitapmate", "$level $src $msg") }
}

actual fun installUncaughtHandler(onCrash: (threadName: String, error: Throwable) -> Unit) {
    val default = Thread.getDefaultUncaughtExceptionHandler()
    Thread.setDefaultUncaughtExceptionHandler { thread, error ->
        onCrash(thread.name, error)
        default?.uncaughtException(thread, error)
    }
}

actual fun Throwable.isMissingPlatformApi(): Boolean = this is LinkageError

actual fun <T> newThreadSafeSet(): MutableSet<T> = ConcurrentHashMap.newKeySet()

actual fun <K, V> newThreadSafeMap(): MutableMap<K, V> = ConcurrentHashMap()

actual class PlatformLock

actual fun <T> withPlatformLock(lock: PlatformLock, block: () -> T): T = synchronized(lock, block)

actual fun deleteFileIfExists(path: String): Boolean = File(path).delete()

actual fun fileExists(path: String): Boolean = File(path).exists()

actual fun readFileBytes(path: String): ByteArray? = File(path).takeIf(File::exists)?.readBytes()

actual fun writeFileBytes(path: String, bytes: ByteArray) {
    val file = File(path)
    file.parentFile?.mkdirs()
    file.writeBytes(bytes)
}
