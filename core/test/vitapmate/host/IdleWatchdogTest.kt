package vitapmate.host

import java.util.concurrent.atomic.AtomicInteger
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

class IdleWatchdogTest {
    private class FakeClock {
        var nowMs: Long = 0L
            private set
        private var nextWakeMs: Long? = null
        private var waiter: CompletableDeferred<Unit>? = null
        private var parked = CompletableDeferred<Unit>()

        suspend fun sleep(durationMs: Long) {
            val wakeAt = nowMs + durationMs
            val signal = CompletableDeferred<Unit>()
            synchronized(this) {
                nextWakeMs = wakeAt
                waiter = signal
                parked.complete(Unit)
            }
            try {
                signal.await()
            } finally {
                synchronized(this) {
                    if (waiter === signal) {
                        waiter = null
                        nextWakeMs = null
                    }
                }
            }
        }

        suspend fun awaitParked() {
            val signal = synchronized(this) { parked }
            signal.await()
        }

        fun advance(deltaMs: Long) {
            val toWake = synchronized(this) {
                nowMs += deltaMs
                val target = nextWakeMs
                if (target != null && nowMs >= target) {
                    parked = CompletableDeferred()
                    nextWakeMs = null
                    waiter.also { waiter = null }
                } else {
                    null
                }
            }
            toWake?.complete(Unit)
        }
    }

    @Test
    fun `fires once after timeoutMs of inactivity`() = runBlocking {
        val clock = FakeClock()
        val fires = AtomicInteger(0)
        val fired = CompletableDeferred<Unit>()

        withTimeout(2_000) {
            coroutineScope {
                val watchdog = IdleWatchdog(this, timeoutMs = 30_000L, clockMs = { clock.nowMs }, sleepMs = clock::sleep) {
                    fires.incrementAndGet()
                    fired.complete(Unit)
                }
                watchdog.start()
                clock.awaitParked()

                clock.advance(29_999L)
                assertFalse(watchdog.timedOut)
                assertEquals(0, fires.get())

                clock.advance(1L)
                fired.await()
                assertTrue(watchdog.timedOut)
                assertEquals(1, fires.get())

                // Further resets after firing do nothing.
                watchdog.reset()
                assertEquals(1, fires.get())
            }
        }
    }

    @Test
    fun `reset keeps transfer alive past timeoutMs total elapsed time then fires once idle`() = runBlocking {
        val clock = FakeClock()
        val fires = AtomicInteger(0)
        val fired = CompletableDeferred<Unit>()

        withTimeout(2_000) {
            coroutineScope {
                val watchdog = IdleWatchdog(this, timeoutMs = 30_000L, clockMs = { clock.nowMs }, sleepMs = clock::sleep) {
                    fires.incrementAndGet()
                    fired.complete(Unit)
                }
                watchdog.start()
                clock.awaitParked()

                // Chunk arrives at 20 s -> extends deadline to 50 s.
                clock.advance(20_000L)
                watchdog.reset()
                clock.advance(10_000L) // reaches original 30 s wake, must re-arm for 20 s more
                clock.awaitParked()
                assertFalse(watchdog.timedOut)
                assertEquals(0, fires.get())

                // Chunk arrives at 45 s -> extends deadline to 75 s (total elapsed > 30 s).
                clock.advance(15_000L)
                watchdog.reset()
                clock.advance(5_000L) // reaches 50 s wake, must re-arm for 25 s more
                clock.awaitParked()
                assertFalse(watchdog.timedOut)
                assertEquals(0, fires.get())

                // No more chunks: fires at 75 s (30 s after last reset at 45 s).
                clock.advance(25_000L)
                fired.await()
                assertTrue(watchdog.timedOut)
                assertEquals(1, fires.get())
            }
        }
    }

    @Test
    fun `stop disarms watchdog before timeout and completes scope promptly`() = runBlocking {
        val clock = FakeClock()
        val fires = AtomicInteger(0)

        withTimeout(2_000) {
            coroutineScope {
                val watchdog = IdleWatchdog(this, timeoutMs = 30_000L, clockMs = { clock.nowMs }, sleepMs = clock::sleep) {
                    fires.incrementAndGet()
                }
                watchdog.start()
                clock.awaitParked()

                clock.advance(15_000L)
                watchdog.stop()
                watchdog.reset()
                assertFalse(watchdog.timedOut)
            }
        }
        assertEquals(0, fires.get())
    }
}
