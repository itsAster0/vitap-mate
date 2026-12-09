package vitapmate.platform

// Android/JVM runtime primitives with pure-Kotlin signatures, isolated here so Wave 2B can split
// them cleanly into expect/actual declarations across Android and iOS targets.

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
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

@Volatile
private var runtimeAppContext: Context? = null

internal fun attachRuntimeContext(context: Context) {
    runtimeAppContext = context.applicationContext
}

private val mainLooper: Looper? by lazy { runCatching { Looper.getMainLooper() }.getOrNull() }
private val mainHandler: Handler? by lazy { mainLooper?.let(::Handler) }

fun isMainThread(): Boolean {
    val looper = mainLooper ?: return true
    return Looper.myLooper() == looper
}

fun postMain(block: () -> Unit) {
    val handler = mainHandler
    if (handler == null) block() else handler.post(block)
}

fun nowMs(): Long = System.currentTimeMillis()

fun nanoTime(): Long = System.nanoTime()

fun localOffsetMs(ms: Long): Long = TimeZone.getDefault().getOffset(ms).toLong()

fun localZoneShortName(ms: Long): String {
    val local = TimeZone.getDefault()
    return local.getDisplayName(local.inDaylightTime(Date(ms)), TimeZone.SHORT)
}

fun is24HourClock(): Boolean {
    val ctx = runtimeAppContext ?: return false
    return runCatching { DateFormat.is24HourFormat(ctx) }.getOrDefault(false)
}

fun platformClockShiftMin(): Long = runCatching {
    Class.forName("android.os.SystemProperties").getMethod("get", String::class.java, String::class.java)
        .invoke(null, "debug.vitapmate.clock_shift_min", "0") as String
}.getOrNull()?.trim()?.toLongOrNull() ?: 0L

fun <T> traceSync(label: String, block: () -> T): T = trace(label, block)

suspend fun <T> traceAsyncSection(label: String, cookie: Int, block: suspend () -> T): T =
    traceAsync(label, cookie, block)

fun platformLogFallback(level: String, src: String, msg: String) {
    runCatching { android.util.Log.println(android.util.Log.WARN, "vitapmate", "$level $src $msg") }
}

fun installUncaughtHandler(onCrash: (threadName: String, error: Throwable) -> Unit) {
    val default = Thread.getDefaultUncaughtExceptionHandler()
    Thread.setDefaultUncaughtExceptionHandler { thread, error ->
        onCrash(thread.name, error)
        default?.uncaughtException(thread, error)
    }
}

fun <T> newThreadSafeSet(): MutableSet<T> = ConcurrentHashMap.newKeySet()

fun <K, V> newThreadSafeMap(): MutableMap<K, V> = ConcurrentHashMap()

class PlatformLock

fun <T> withPlatformLock(lock: PlatformLock, block: () -> T): T = synchronized(lock, block)

class AtomicFlag(initial: Boolean) {
    private val raw = AtomicBoolean(initial)

    fun compareAndSet(expected: Boolean, next: Boolean): Boolean = raw.compareAndSet(expected, next)
    fun get(): Boolean = raw.get()
    fun set(value: Boolean) = raw.set(value)
}

class AtomicRef<T>(initial: T) {
    private val raw = AtomicReference(initial)

    fun get(): T = raw.get()
    fun set(value: T) = raw.set(value)
    fun getAndSet(value: T): T = raw.getAndSet(value)
}

fun deleteFileIfExists(path: String): Boolean = File(path).delete()

fun fileExists(path: String): Boolean = File(path).exists()

fun readFileBytes(path: String): ByteArray? = File(path).takeIf(File::exists)?.readBytes()

fun writeFileBytes(path: String, bytes: ByteArray) {
    val file = File(path)
    file.parentFile?.mkdirs()
    file.writeBytes(bytes)
}
