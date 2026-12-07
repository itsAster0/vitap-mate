package vitapmate.data

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking

class OffMainTest {
    @Test
    fun `offMain returns value on success`() = runBlocking {
        assertEquals("ok", offMain("test", "read") { "ok" })
    }

    @Test
    fun `offMain returns null on Exception and LinkageError`() = runBlocking {
        assertNull(offMain<String>("test", "security") { throw SecurityException("denied") })
        assertNull(offMain<String>("test", "missing api") { throw NoSuchMethodError("AutomaticZenRule.Builder") })
        assertNull(offMain<String>("test", "missing class") { throw NoClassDefFoundError("AutomaticZenRule\$Builder") })
    }

    @Test
    fun `offMain rethrows CancellationException and non-LinkageError Error`() = runBlocking {
        assertFailsWith<CancellationException> {
            offMain<String>("test", "cancelled") { throw CancellationException("stop") }
        }
        assertFailsWith<AssertionError> {
            offMain<String>("test", "assertion") { throw AssertionError("bug") }
        }
    }
}
