package vitapmate.data

import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.coroutines.CoroutineContext
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.supervisorScope
import kotlinx.coroutines.withTimeout

class LoadGateTest {
    @Test
    fun `await suspends until load succeeds and later calls reuse cached value`() = runBlocking {
        val gate = LoadGate<String>()
        val calls = AtomicInteger(0)
        assertNull(gate.getOrNull())

        val pending = async(Dispatchers.IO) { gate.await() }
        val loaded = gate.load {
            calls.incrementAndGet()
            "settings"
        }

        assertEquals("settings", loaded)
        assertEquals("settings", gate.getOrNull())
        withTimeout(2_000) {
            assertEquals("settings", pending.await())
            assertEquals("settings", gate.load { calls.incrementAndGet(); "second" })
            assertEquals("settings", gate.ensureLoaded { calls.incrementAndGet(); "third" })
        }
        assertEquals(1, calls.get())
    }

    @Test
    fun `load failure unblocks await and ensureLoaded exceptionally without retrying`() = runBlocking {
        val gate = LoadGate<String>()
        val calls = AtomicInteger(0)

        supervisorScope {
            val pending = async(Dispatchers.IO) { gate.await() }
            val thrown = assertFailsWith<IllegalStateException> {
                gate.load {
                    calls.incrementAndGet()
                    error("corrupt settings")
                }
            }
            assertEquals("corrupt settings", thrown.message)
            assertNull(gate.getOrNull())

            withTimeout(2_000) {
                val fromAwait = assertFailsWith<IllegalStateException> { pending.await() }
                assertEquals("corrupt settings", fromAwait.message)
                val fromEnsure = assertFailsWith<IllegalStateException> {
                    gate.ensureLoaded { calls.incrementAndGet(); "retry" }
                }
                assertEquals("corrupt settings", fromEnsure.message)
                val fromLoad = assertFailsWith<IllegalStateException> {
                    gate.load { calls.incrementAndGet(); "retry" }
                }
                assertEquals("corrupt settings", fromLoad.message)
            }
            assertEquals(1, calls.get())
        }
    }

    @Test
    fun `ensureLoaded hops to supplied dispatcher once and skips dispatch after loaded`() = runBlocking {
        val gate = LoadGate<String>()
        val workerName = AtomicReference<String?>(null)
        val executor = Executors.newSingleThreadExecutor { runnable ->
            Thread(runnable, "settings-io-test")
        }
        val dispatcher = executor.asCoroutineDispatcher()
        try {
            val value = gate.ensureLoaded(dispatcher) {
                workerName.set(Thread.currentThread().name)
                "loaded-off-main"
            }
            assertEquals("loaded-off-main", value)
            assertTrue(workerName.get()?.startsWith("settings-io-test") == true)

            val forbidDispatch = object : CoroutineDispatcher() {
                override fun dispatch(context: CoroutineContext, block: Runnable) {
                    error("should not dispatch once already loaded")
                }
            }
            val cached = gate.ensureLoaded(forbidDispatch) { error("should not invoke open again") }
            assertEquals("loaded-off-main", cached)
            assertTrue(gate.getOrNull() == "loaded-off-main")
        } finally {
            dispatcher.close()
            executor.shutdownNow()
        }
    }
}
