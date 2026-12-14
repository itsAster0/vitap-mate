@file:OptIn(ExperimentalAtomicApi::class)

package vitapmate.data

import kotlin.concurrent.atomics.AtomicInt
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import kotlin.concurrent.atomics.incrementAndFetch
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.supervisorScope
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeout

class LoadGateTest {
    @Test
    fun `await suspends until load succeeds and later calls reuse cached value`() = runTest {
        val gate = LoadGate<String>()
        val calls = AtomicInt(0)
        assertNull(gate.getOrNull())

        val pending = async(start = CoroutineStart.UNDISPATCHED) { gate.await() }
        val loaded = gate.load {
            calls.incrementAndFetch()
            "settings"
        }

        assertEquals("settings", loaded)
        assertEquals("settings", gate.getOrNull())
        withTimeout(2_000) {
            assertEquals("settings", pending.await())
            assertEquals("settings", gate.load { calls.incrementAndFetch(); "second" })
            assertEquals("settings", gate.ensureLoaded { calls.incrementAndFetch(); "third" })
        }
        assertEquals(1, calls.load())
    }

    @Test
    fun `load failure unblocks await and ensureLoaded exceptionally without retrying`() = runTest {
        val gate = LoadGate<String>()
        val calls = AtomicInt(0)

        supervisorScope {
            val pending = async(start = CoroutineStart.UNDISPATCHED) { gate.await() }
            val thrown = assertFailsWith<IllegalStateException> {
                gate.load {
                    calls.incrementAndFetch()
                    error("corrupt settings")
                }
            }
            assertEquals("corrupt settings", thrown.message)
            assertNull(gate.getOrNull())

            withTimeout(2_000) {
                val fromAwait = assertFailsWith<IllegalStateException> { pending.await() }
                assertEquals("corrupt settings", fromAwait.message)
                val fromEnsure = assertFailsWith<IllegalStateException> {
                    gate.ensureLoaded { calls.incrementAndFetch(); "retry" }
                }
                assertEquals("corrupt settings", fromEnsure.message)
                val fromLoad = assertFailsWith<IllegalStateException> {
                    gate.load { calls.incrementAndFetch(); "retry" }
                }
                assertEquals("corrupt settings", fromLoad.message)
            }
            assertEquals(1, calls.load())
        }
    }
}
