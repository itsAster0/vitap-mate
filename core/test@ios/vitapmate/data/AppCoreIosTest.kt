@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.data

import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.IO
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeout
import platform.Foundation.NSDate
import platform.Foundation.NSFileManager
import platform.Foundation.NSRunLoop
import platform.Foundation.dateWithTimeIntervalSinceNow
import platform.Foundation.runUntilDate
import vitapmate.core.DocSort
import vitapmate.platform.BiometricFetchState
import vitapmate.platform.Platform
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.filesDir
import vitapmate.platform.readFileBytes
import vitapmate.platform.writeFileBytes

/** The whole start on the real ports, signed out and with its server on a closed local port. */
class AppCoreIosTest {
    /** Runs [block] off the main thread while the main queue keeps going, as in the app. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private fun test(block: suspend () -> Unit) {
        val run = CoroutineScope(Dispatchers.IO).async { withTimeout(30_000) { block() } }
        while (!run.isCompleted) NSRunLoop.currentRunLoop.runUntilDate(NSDate.dateWithTimeIntervalSinceNow(0.01))
        run.getCompleted()
    }

    private fun documents() = NSFileManager.defaultManager.contentsOfDirectoryAtPath(filesDir, null).orEmpty().map { it as String }.toSet()

    private suspend fun until(what: String, check: () -> Boolean) {
        repeat(500) { if (check()) return else delay(10) }
        error("never: $what")
    }

    @Test fun startsAndKeepsDocs() {
        val before = documents()
        writeFileBytes("forwarding_server", "http://127.0.0.1:9".encodeToByteArray())
        try {
            AppCore.startIos()
            AppCore.startIos()
            test {
                assertNotNull(AppCore.await())
                docs()
                // No calendar kept means no missing days, so Rust ends the run without a fetch.
                Platform.biometricFetch.start("AP2026271", listOf(1, 2))
                val end = Platform.biometricFetch.state("AP2026271").first { it?.running == false && !it.enqueued }
                assertEquals(BiometricFetchState(running = false, enqueued = false, succeeded = true, failed = false, done = 2, total = 2), end)
            }
        } finally {
            (documents() - before).forEach { deleteFileIfExists(it) }
        }
    }

    private suspend fun docs() {
        val stale = Docs.loaded().map { it.id }
        stale.forEach { Docs.remove(it) }
        Downloads.list().orEmpty().forEach { deleteFileIfExists(it.uri) }

        val bytes = byteArrayOf(1, 2, 3)
        val first = Docs.save("a/b:pass", "application/pdf", bytes, "outing", id = "outing:1")
        assertEquals("vitapmate/b_pass.pdf", first.uri)
        assertTrue(Docs.exists(first))
        assertContentEquals(bytes, Docs.readBytes(first))
        assertEquals("$filesDir/vitapmate/b_pass.pdf", Docs.pathOf(first))
        assertEquals("application/pdf", Docs.mimeOf(first.file))

        // The same id again replaces the file; the same name under another id doesn't.
        val again = Docs.save("b_pass.pdf", null, byteArrayOf(4), "outing", id = "outing:1")
        assertFalse(Docs.exists(first))
        val other = Docs.save(again.file, null, byteArrayOf(5), "outing", id = "outing:2")
        assertContentEquals(byteArrayOf(4), Docs.readBytes(again))
        assertContentEquals(byteArrayOf(5), Docs.readBytes(other))

        Docs.rename("outing:1", "Pass")
        until("renamed") { Docs.byId("outing:1")?.name == "Pass" }
        Docs.sort = DocSort.NAME_ASCENDING
        until("sorted") { Docs.sort == DocSort.NAME_ASCENDING }

        // What the student does in the Files app.
        deleteFileIfExists(other.uri!!)
        writeFileBytes("vitapmate/notes.txt", "hello".encodeToByteArray())
        Docs.refresh()
        until("caught up") { Docs.byId("outing:2") == null && Docs.docs.any { it.file == "notes.txt" } }

        Docs.remove("outing:1")
        until("removed") { Docs.byId("outing:1") == null }
        assertNull(readFileBytes(again.uri!!))
    }
}
