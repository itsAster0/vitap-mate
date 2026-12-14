@file:OptIn(ExperimentalAtomicApi::class)

package vitapmate.platform

import kotlin.concurrent.atomics.AtomicBoolean
import kotlin.concurrent.atomics.AtomicReference
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import kotlinx.coroutines.CoroutineDispatcher

/** Multiplatform I/O dispatcher: `IoDispatcher` on Android/iOS, `Dispatchers.Default` on wasmJs. */
expect val IoDispatcher: CoroutineDispatcher

/** Android's `Context`, so common members can keep taking one; iOS has none. */
expect abstract class PlatformContext

internal expect val PlatformContext.filesPath: String

expect fun isMainThread(): Boolean

expect fun postMain(block: () -> Unit)

expect fun nowMs(): Long

expect fun nanoTime(): Long

expect fun localOffsetMs(ms: Long): Long

expect fun localZoneShortName(ms: Long): String

expect fun is24HourClock(): Boolean

expect fun platformClockShiftMin(): Long

expect fun <T> traceSync(label: String, block: () -> T): T

expect suspend fun <T> traceAsyncSection(label: String, cookie: Int, block: suspend () -> T): T

expect fun platformLogFallback(level: String, src: String, msg: String)

expect fun installUncaughtHandler(onCrash: (threadName: String, error: Throwable) -> Unit)

/** A `LinkageError`: an OEM Android build left out a platform method that AOSP has. */
expect fun Throwable.isMissingPlatformApi(): Boolean

expect fun <T> newThreadSafeSet(): MutableSet<T>

expect fun <K, V> newThreadSafeMap(): MutableMap<K, V>

/** A reentrant lock for [withPlatformLock]. */
expect class PlatformLock()

expect fun <T> withPlatformLock(lock: PlatformLock, block: () -> T): T

class AtomicFlag(initial: Boolean) {
    private val raw = AtomicBoolean(initial)

    fun compareAndSet(expected: Boolean, next: Boolean): Boolean = raw.compareAndSet(expected, next)
    fun get(): Boolean = raw.load()
    fun set(value: Boolean) = raw.store(value)
}

class AtomicRef<T>(initial: T) {
    private val raw = AtomicReference(initial)

    fun get(): T = raw.load()
    fun set(value: T) = raw.store(value)
    fun getAndSet(value: T): T = raw.exchange(value)
}

// On iOS a relative path is inside the app's Documents: the folder's own path changes with app updates.

expect fun deleteFileIfExists(path: String): Boolean

expect fun fileExists(path: String): Boolean

expect fun readFileBytes(path: String): ByteArray?

expect fun writeFileBytes(path: String, bytes: ByteArray)
