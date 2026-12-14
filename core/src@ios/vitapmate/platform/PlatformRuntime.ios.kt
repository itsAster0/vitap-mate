@file:OptIn(ExperimentalForeignApi::class, ExperimentalNativeApi::class)

package vitapmate.platform

import kotlin.experimental.ExperimentalNativeApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import platform.Foundation.NSCachesDirectory
import platform.Foundation.NSData
import platform.Foundation.NSDate
import platform.Foundation.NSDateFormatter
import platform.Foundation.NSDocumentDirectory
import platform.Foundation.NSFileManager
import platform.Foundation.NSLocale
import platform.Foundation.NSLog
import platform.Foundation.NSProcessInfo
import platform.Foundation.NSRecursiveLock
import platform.Foundation.NSSearchPathDirectory
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSString
import platform.Foundation.NSThread
import platform.Foundation.NSTimeZone
import platform.Foundation.NSUserDomainMask
import platform.Foundation.currentLocale
import platform.Foundation.dataWithContentsOfFile
import platform.Foundation.dateWithTimeIntervalSince1970
import platform.Foundation.localTimeZone
import platform.Foundation.stringByDeletingLastPathComponent
import platform.Foundation.timeIntervalSince1970
import platform.Foundation.writeToFile
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_main_queue
import vitapmate.host.toByteArray
import vitapmate.host.toNSData

actual val IoDispatcher: CoroutineDispatcher get() = Dispatchers.IO

actual abstract class PlatformContext private constructor()

internal actual val PlatformContext.filesPath: String get() = filesDir

/** The app's Documents and Caches folders. */
internal val filesDir: String by lazy { folder(NSDocumentDirectory) }
internal val cacheDir: String by lazy { folder(NSCachesDirectory) }

private fun folder(kind: NSSearchPathDirectory): String {
    val path = NSSearchPathForDirectoriesInDomains(kind, NSUserDomainMask, true).first() as String
    makeFolder(path)
    return path
}

internal fun makeFolder(path: String): Boolean =
    NSFileManager.defaultManager.createDirectoryAtPath(path, withIntermediateDirectories = true, attributes = null, error = null)

/** [path] itself, or under Documents when it is relative. */
internal fun absolutePath(path: String): String = if (path.startsWith("/")) path else "$filesDir/$path"

actual fun isMainThread(): Boolean = NSThread.isMainThread

actual fun postMain(block: () -> Unit) = dispatch_async(dispatch_get_main_queue(), block)

actual fun nowMs(): Long = (NSDate().timeIntervalSince1970 * 1000).toLong()

actual fun nanoTime(): Long = (NSProcessInfo.processInfo.systemUptime * 1e9).toLong()

private fun date(ms: Long) = NSDate.dateWithTimeIntervalSince1970(ms / 1000.0)

actual fun localOffsetMs(ms: Long): Long = NSTimeZone.localTimeZone.secondsFromGMTForDate(date(ms)) * 1000L

actual fun localZoneShortName(ms: Long): String = NSTimeZone.localTimeZone.let { it.abbreviationForDate(date(ms)) ?: it.name }

/** "j" is the hour as the student's region and settings write it: with AM/PM ("a") or not. */
actual fun is24HourClock(): Boolean =
    NSDateFormatter.dateFormatFromTemplate("j", options = 0u, locale = NSLocale.currentLocale)?.contains('a') == false

actual fun platformClockShiftMin(): Long = 0L

actual fun <T> traceSync(label: String, block: () -> T): T = block()

actual suspend fun <T> traceAsyncSection(label: String, cookie: Int, block: suspend () -> T): T = block()

// The line goes in as an argument: a % in it must not be read as a format.
actual fun platformLogFallback(level: String, src: String, msg: String) = NSLog("%@", "vitapmate $level $src $msg")

actual fun installUncaughtHandler(onCrash: (threadName: String, error: Throwable) -> Unit) {
    setUnhandledExceptionHook { error ->
        onCrash(if (NSThread.isMainThread) "main" else NSThread.currentThread.name.orEmpty(), error)
        // A hook that returns leaves the app running after a coroutine's uncaught error.
        terminateWithUnhandledException(error)
    }
}

actual fun Throwable.isMissingPlatformApi(): Boolean = false

actual fun <T> newThreadSafeSet(): MutableSet<T> = LockedSet()

actual fun <K, V> newThreadSafeMap(): MutableMap<K, V> = LockedMap()

actual class PlatformLock {
    internal val raw = NSRecursiveLock()
}

actual fun <T> withPlatformLock(lock: PlatformLock, block: () -> T): T {
    lock.raw.lock()
    try {
        return block()
    } finally {
        lock.raw.unlock()
    }
}

/** Iterating goes over a copy, so removing through the iterator changes nothing. */
private class LockedSet<T> : AbstractMutableSet<T>() {
    private val lock = PlatformLock()
    private val raw = LinkedHashSet<T>()

    override val size: Int get() = withPlatformLock(lock) { raw.size }
    override fun contains(element: T): Boolean = withPlatformLock(lock) { element in raw }
    override fun add(element: T): Boolean = withPlatformLock(lock) { raw.add(element) }
    override fun remove(element: T): Boolean = withPlatformLock(lock) { raw.remove(element) }
    override fun clear() = withPlatformLock(lock) { raw.clear() }
    override fun iterator(): MutableIterator<T> = withPlatformLock(lock) { raw.toMutableList() }.iterator()
}

/** [entries], [keys] and [values] are copies: changing them changes nothing. */
private class LockedMap<K, V> : AbstractMutableMap<K, V>() {
    private val lock = PlatformLock()
    private val raw = LinkedHashMap<K, V>()

    override val size: Int get() = withPlatformLock(lock) { raw.size }
    override val entries: MutableSet<MutableMap.MutableEntry<K, V>> get() = withPlatformLock(lock) { LinkedHashMap(raw) }.entries
    override val keys: MutableSet<K> get() = withPlatformLock(lock) { LinkedHashSet(raw.keys) }
    override val values: MutableCollection<V> get() = withPlatformLock(lock) { raw.values.toMutableList() }
    override fun containsKey(key: K): Boolean = withPlatformLock(lock) { raw.containsKey(key) }
    override fun get(key: K): V? = withPlatformLock(lock) { raw[key] }
    override fun put(key: K, value: V): V? = withPlatformLock(lock) { raw.put(key, value) }
    override fun remove(key: K): V? = withPlatformLock(lock) { raw.remove(key) }
    override fun clear() = withPlatformLock(lock) { raw.clear() }
}

actual fun deleteFileIfExists(path: String): Boolean = NSFileManager.defaultManager.removeItemAtPath(absolutePath(path), error = null)

actual fun fileExists(path: String): Boolean = NSFileManager.defaultManager.fileExistsAtPath(absolutePath(path))

actual fun readFileBytes(path: String): ByteArray? = NSData.dataWithContentsOfFile(absolutePath(path))?.toByteArray()

@Suppress("CAST_NEVER_SUCCEEDS") // A Kotlin String is an NSString on Apple platforms.
actual fun writeFileBytes(path: String, bytes: ByteArray) {
    val to = absolutePath(path)
    makeFolder((to as NSString).stringByDeletingLastPathComponent)
    check(bytes.toNSData().writeToFile(to, atomically = true)) { "can't write the file" }
}
