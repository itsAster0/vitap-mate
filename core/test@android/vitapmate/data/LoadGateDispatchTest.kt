package vitapmate.data

import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference
import kotlin.coroutines.CoroutineContext
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking

class LoadGateDispatchTest {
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
