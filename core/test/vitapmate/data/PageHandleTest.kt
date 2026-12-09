package vitapmate.data

import kotlin.test.Test
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

class PageHandleTest {
    @Test
    fun `early close unblocks refresh and reloadCache without hanging`() = runBlocking {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        try {
            val handle = PageHandle<String>("test_close", scope) { null }
            val pendingRefresh = async(Dispatchers.IO) { handle.refresh("pull") }
            val pendingReload = async(Dispatchers.IO) { handle.reloadCache() }
            handle.close()
            withTimeout(2_000) {
                pendingRefresh.await()
                pendingReload.await()
                // Subsequent calls on an already-closed handle must also return promptly.
                handle.refresh("retry")
                handle.reloadCache()
            }
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun `watch open failure unblocks refresh and reloadCache without hanging`() = runBlocking {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        try {
            val handle = PageHandle<String>("test_fail_open", scope) { null }
            val pendingRefresh = async(Dispatchers.IO) { handle.refresh("pull") }
            val pendingReload = async(Dispatchers.IO) { handle.reloadCache() }
            handle.failOpen(IllegalStateException("watch init failed"))
            withTimeout(2_000) {
                pendingRefresh.await()
                pendingReload.await()
                handle.refresh("retry")
                handle.reloadCache()
            }
        } finally {
            scope.cancel()
        }
    }
}
