@file:OptIn(ExperimentalForeignApi::class, ExperimentalUnsignedTypes::class)

package vitapmate.host

import kotlin.io.encoding.Base64
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContains
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.IntVar
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.alloc
import kotlinx.cinterop.convert
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.sizeOf
import kotlinx.cinterop.usePinned
import kotlinx.cinterop.value
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import platform.CoreCrypto.CC_SHA1
import platform.Foundation.NSData
import platform.Foundation.NSFileManager
import platform.Foundation.NSHTTPCookie
import platform.Foundation.NSHTTPCookieStorage
import platform.Foundation.NSLock
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUUID
import platform.Foundation.dataWithContentsOfFile
import platform.posix.AF_INET
import platform.posix.INADDR_LOOPBACK
import platform.posix.SHUT_RDWR
import platform.posix.SOCK_STREAM
import platform.posix.SOL_SOCKET
import platform.posix.SO_NOSIGPIPE
import platform.posix.accept
import platform.posix.bind
import platform.posix.close
import platform.posix.getsockname
import platform.posix.listen
import platform.posix.recv
import platform.posix.send
import platform.posix.setsockopt
import platform.posix.shutdown
import platform.posix.sockaddr_in
import platform.posix.socket
import platform.posix.socklen_tVar
import vitapmate.core.Core
import vitapmate.core.DevAction
import vitapmate.core.DevConfig
import vitapmate.core.FileLink
import vitapmate.core.Header
import vitapmate.core.HttpRequest
import vitapmate.core.PlatformCleanup
import vitapmate.core.InstallChannel
import vitapmate.core.PlatformConfig
import vitapmate.core.ProofFrame
import vitapmate.core.ProofOpened
import vitapmate.core.SecretOpen
import vitapmate.core.TransportError
import vitapmate.data.Docs
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.fileExists
import vitapmate.platform.readFileBytes

private const val VTOP = "https://vtop.test.invalid/vtop/content"

class IosHostPortsTest {
    private val server = TestServer()

    @AfterTest fun stop() {
        server.stop()
        IosCookiePort.clear()
    }

    private fun request(path: String, method: String = "GET", body: String = "", headers: List<Header> = emptyList(), timeoutMs: UInt = 5_000u, downloadTo: String? = null) =
        HttpRequest(method, "http://127.0.0.1:${server.port}$path", headers, body.encodeToByteArray(), timeoutMs, 5_000u, downloadTo)

    private fun test(block: suspend CoroutineScope.() -> Unit) = runBlocking { withTimeout(30_000, block) }

    // --- secrets ---

    @Test fun secretsRoundTripPerAlias() {
        val plain = "pässword🦀".encodeToByteArray()
        for (alias in listOf("test.a", "test.b")) {
            val sealed = IosSecretPort.seal(alias, plain)
            assertFalse(sealed.decodeToString().contains("ssword"))
            assertFalse(sealed.contentEquals(IosSecretPort.seal(alias, plain)))
            assertContentEquals(plain, assertIs<SecretOpen.Opened>(IosSecretPort.open(alias, sealed)).plain)
        }
        val empty = IosSecretPort.seal("test.a", ByteArray(0))
        assertEquals(0, assertIs<SecretOpen.Opened>(IosSecretPort.open("test.a", empty)).plain.size)
    }

    @Test fun secretsThatCannotOpenAreWrongKey() {
        val sealed = IosSecretPort.seal("test.a", byteArrayOf(1, 2, 3))
        IosSecretPort.seal("test.b", byteArrayOf(1))
        for (at in listOf(0, 5, 70, sealed.lastIndex)) {
            val tampered = sealed.copyOf().also { it[at] = (it[at].toInt() xor 1).toByte() }
            assertEquals(SecretOpen.WrongKey, IosSecretPort.open("test.a", tampered), "byte $at")
        }
        assertEquals(SecretOpen.WrongKey, IosSecretPort.open("test.b", sealed))
        assertEquals(SecretOpen.WrongKey, IosSecretPort.open("test.never-${NSUUID().UUIDString}", sealed))
        assertEquals(SecretOpen.WrongKey, IosSecretPort.open("test.a", byteArrayOf(1)))
        assertEquals(SecretOpen.WrongKey, IosSecretPort.open("test.a", ByteArray(0)))
    }

    // --- cookies ---

    @Test fun cookiesMatchReplaceExpireAndClear() {
        assertNull(IosCookiePort.cookie(VTOP))
        IosCookiePort.setCookies(VTOP, listOf("JSESSIONID=A1; Path=/vtop; Secure; HttpOnly", "wide=1; Path=/; Expires=Wed, 09 Jun 2100 10:18:14 GMT"))
        assertEquals("JSESSIONID=A1; wide=1", IosCookiePort.cookie(VTOP))
        assertEquals("wide=1", IosCookiePort.cookie("https://vtop.test.invalid/other"))
        assertEquals("wide=1", IosCookiePort.cookie(VTOP.replace("https", "http")))
        assertNull(IosCookiePort.cookie("https://sub.vtop.test.invalid/vtop/"))
        repeat(200) {
            IosCookiePort.setCookies(VTOP, listOf("JSESSIONID=R$it; Path=/vtop; Secure; HttpOnly"))
            assertEquals("JSESSIONID=R$it; wide=1", IosCookiePort.cookie(VTOP))
        }
        IosCookiePort.setCookies(VTOP, listOf("wide=; Path=/; Max-Age=0"))
        assertEquals("JSESSIONID=R199", IosCookiePort.cookie(VTOP))
        assertContains(IosCookiePort.exportCookieEditorJson(), "\"R199\"")
        IosCookiePort.clear()
        assertNull(IosCookiePort.cookie(VTOP))
        assertEquals("[]", IosCookiePort.exportCookieEditorJson().filterNot(Char::isWhitespace))
    }

    /** What ending the app does: the storage drops session cookies, the file stays. */
    private fun relaunch() {
        val storage = NSHTTPCookieStorage.sharedHTTPCookieStorage
        storage.cookies.orEmpty().forEach { storage.deleteCookie(it as NSHTTPCookie) }
        IosCookiePort.restored = false
    }

    @Test fun flushedSessionCookiesComeBackAndClearedOnesDoNot() {
        IosCookiePort.setCookies(VTOP, listOf("JSESSIONID=KEEP; Path=/vtop; Secure; HttpOnly"))
        IosCookiePort.flush()
        relaunch()
        assertEquals("JSESSIONID=KEEP", IosCookiePort.cookie(VTOP))
        assertNull(IosCookiePort.cookie(VTOP.replace("https", "http")))
        assertContains(IosCookiePort.exportCookieEditorJson().filterNot(Char::isWhitespace), "\"httpOnly\":true")
        IosCookiePort.clear()
        relaunch()
        assertNull(IosCookiePort.cookie(VTOP))
    }

    // --- system ---

    @Test fun systemPort() {
        val kinds = mutableListOf<PlatformCleanup>()
        val system = IosSystemPort(kinds::add)
        assertTrue(system.connectivity().validated)
        // DER of "Sectigo Public Server Authentication Root R46", from Apple's store.
        assertContains(system.trustRoots().single().decodeToString(), "Root R46")
        IosCookiePort.setCookies(VTOP, listOf("a=1"))
        PlatformCleanup.entries.forEach(system::onPlatformCleanup)
        assertEquals(PlatformCleanup.entries.toList(), kinds)
        assertNull(IosCookiePort.cookie(VTOP))
        IosSystemPort { error("cleanup") }.onPlatformCleanup(PlatformCleanup.STUDENT_FORGOTTEN)
        system.openUrl("tel:100")
    }

    // --- HTTP ---

    @Test fun httpSendsOneHopAndKeepsNoCookies() = test {
        val net = IosNetPort()
        val first = net.httpSend(request("/cookies"))
        assertEquals(
            listOf("a=1; Path=/; Expires=Wed, 09 Jun 2100 10:18:14 GMT", "b=2; HttpOnly", "c=3"),
            first.headers.filter { it.name.equals("set-cookie", ignoreCase = true) }.map { it.value },
        )
        assertEquals("hi", first.body.decodeToString())
        assertNull(first.savedSize)

        val hop = net.httpSend(request("/redirect", "POST", "q=é", listOf(Header("Cookie", "mine=1; two=2"))))
        assertEquals(302, hop.status.toInt())
        assertEquals("/cookies", hop.headers.single { it.name.equals("location", ignoreCase = true) }.value)
        val (seenFirst, seen) = server.requests
        assertFalse(seenFirst.contains("CFNetwork"))
        assertContains(seen, "\r\nCookie: mine=1; two=2\r\n")
        assertTrue(seen.endsWith("\r\n\r\nq=é"))

        net.httpSend(request("/cookies", "POST"))
        assertContains(server.requests.last(), "Content-Length: 0")
        assertFalse(server.requests.last().contains("Cookie:"))
        assertEquals(3, server.requests.size)
    }

    @Test fun httpBodies() = test {
        val net = IosNetPort()
        val zipped = net.httpSend(request("/gzip"))
        assertEquals("hello hello hello", zipped.body.decodeToString())
        assertTrue(zipped.headers.none { it.name.lowercase() in setOf("content-encoding", "content-length") })

        val file = NSTemporaryDirectory() + NSUUID().UUIDString
        val saved = net.httpSend(request("/big", downloadTo = file))
        assertEquals(TestServer.BIG.toULong(), saved.savedSize)
        assertEquals(0, saved.body.size)
        assertEquals(TestServer.BIG.toULong(), NSData.dataWithContentsOfFile(file)?.length)
        assertFailsWith<TransportError.Other> { net.httpSend(request("/big")) }

        // A download cut short leaves no file.
        assertFailsWith<TransportError.Timeout> { net.httpSend(request("/stall", timeoutMs = 500u, downloadTo = file)) }
        assertFalse(NSFileManager.defaultManager.fileExistsAtPath(file))
        assertFailsWith<TransportError.Other> { net.httpSend(request("/cookies", downloadTo = "/no/such/dir")) }
    }

    @Test fun httpFailures() = test {
        val net = IosNetPort()
        // A kept-alive connection that dies under a POST must not send it twice.
        net.httpSend(request("/cookies"))
        assertFailsWith<TransportError.Connect> { net.httpSend(request("/die", "POST", "once")) }
        assertEquals(1, server.requests.count { it.endsWith("once") })
        val gone = request("/")
        server.stop()
        assertFailsWith<TransportError.Connect> { net.httpSend(gone) }
        assertFailsWith<TransportError.Other> { net.httpSend(gone.copy(url = "file:///etc/hosts")) }
    }

    // --- sockets ---

    private class Events : WsSink {
        val seen = Channel<String>(Channel.UNLIMITED)
        override fun onOpen(id: ULong) { seen.trySend("$id open") }
        override fun onText(id: ULong, text: String) { seen.trySend("$id $text") }
        override fun onClosed(id: ULong, reason: String) { seen.trySend("$id $reason") }
    }

    private fun ws(path: String) = "ws://127.0.0.1:${server.port}$path"

    @Test fun convexSocketEventsWaitForAttachAndStayInOrder() = test {
        val net = IosNetPort()
        val events = Events()
        net.wsOpen(1u, ws("/burst"))
        assertNull(events.seen.tryReceive().getOrNull())
        net.attach(events)
        val expected = listOf("1 open") + (0 until TestServer.BURST).map { "1 m$it" } + "1 closed 4001"
        assertEquals(expected, expected.map { events.seen.receive() })

        net.wsOpen(2u, ws("/echo"))
        assertEquals("2 open", events.seen.receive())
        assertTrue(net.wsSend(2u, "é🦀"))
        assertEquals("2 é🦀", events.seen.receive())
        net.wsDisconnect(2u)
        assertFalse(net.wsSend(2u, "late"))
        assertEquals("2 closed 1000", events.seen.receive())

        net.wsOpen(3u, ws("/refuse"))
        assertEquals("3 HTTP 503", events.seen.receive())
        net.wsOpen(4u, "http://127.0.0.1/")
        assertEquals("4 bad URL", events.seen.receive())
        assertFalse(net.wsSend(9u, "unknown"))
    }

    @Test fun proofSocket() = test {
        val net = IosNetPort()
        val id = assertIs<ProofOpened.Open>(net.proofWsOpen(ws("/echo"), listOf(Header("x-test", "1")), 5_000u)).id
        assertContains(server.requests.single(), "x-test: 1")
        val binary = ByteArray(100_000) { it.toByte() }
        net.proofWsSend(id, ProofFrame.Binary(binary))
        net.proofWsSend(id, ProofFrame.Text("reveal"))
        assertContentEquals(binary, assertIs<ProofFrame.Binary>(net.proofWsReceive(id)).data)
        assertEquals(ProofFrame.Text("reveal"), net.proofWsReceive(id))
        net.proofWsShutdown(id)
        assertNull(net.proofWsReceive(id))
        assertFailsWith<TransportError.Other> { net.proofWsSend(id, ProofFrame.Text("late")) }

        // The verifier's verdict comes right before its close.
        val burst = assertIs<ProofOpened.Open>(net.proofWsOpen(ws("/burst"), emptyList(), 5_000u)).id
        repeat(TestServer.BURST) { assertEquals(ProofFrame.Text("m$it"), net.proofWsReceive(burst)) }
        assertNull(net.proofWsReceive(burst))

        assertEquals(503, assertIs<ProofOpened.Refused>(net.proofWsOpen(ws("/refuse"), emptyList(), 5_000u)).status.toInt())
        assertEquals(302, assertIs<ProofOpened.Refused>(net.proofWsOpen(ws("/redirect"), emptyList(), 5_000u)).status.toInt())
        assertFailsWith<TransportError.Timeout> { net.proofWsOpen(ws("/stall"), emptyList(), 500u) }
        server.stop()
        assertFailsWith<TransportError.Connect> { net.proofWsOpen(ws("/echo"), emptyList(), 5_000u) }
    }

    @Test fun docsDownloadWithTheLinksCookie() = test {
        val net = IosNetPort()
        fun link(path: String) = FileLink("http://127.0.0.1:${server.port}$path", "JSESSIONID=x", "${NSUUID().UUIDString}.pdf", null)
        val good = link("/file")
        val (uri, size) = Docs.fetch(net, good)
        assertEquals("vitapmate/${good.name}" to 2L, uri to size)
        assertEquals("hi", readFileBytes(uri)?.decodeToString())
        assertTrue(deleteFileIfExists(uri))
        assertContains(server.requests.single(), "Cookie: JSESSIONID=x")
        val bad = link("/refuse")
        assertFailsWith<IllegalStateException> { Docs.fetch(net, bad) }
        assertFalse(fileExists("vitapmate/${bad.name}"))
    }

    /** Rust's HTTP through the real ports, against [server] only. */
    @Test fun coreRunsOnTheRealPorts() = test {
        val dir = NSTemporaryDirectory() + NSUUID().UUIDString
        for (d in listOf("data", "cache")) NSFileManager.defaultManager.createDirectoryAtPath("$dir/$d", true, null, null)
        val net = IosNetPort()
        val config = PlatformConfig(DevConfig(0u, 5u, true, 0L), "test", 0uL, "", InstallChannel.DEBUG, proxyOnlyOrigin = null)
        val core = Core("t-1", "$dir/data", "$dir/cache", config, net, IosCookiePort, IosSecretPort, IosSystemPort())
        net.attach(core)
        core.devAction("t-2", DevAction.SetForwardingServer("http://127.0.0.1:${server.port}"))
        val image = core.fetchGuideImage("t-3", "x/pic.png")
        assertEquals("hi", assertNotNull(NSData.dataWithContentsOfFile(image)).toByteArray().decodeToString())
        assertTrue(server.requests.any { it.startsWith("GET /guides/") })
        core.close()
    }
}

/** A loopback HTTP/1.1 and WebSocket server; the path picks what it does. */
private class TestServer {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = NSLock()
    private val heard = mutableListOf<String>()
    private val open = mutableSetOf<Int>()
    private val listener = socket(AF_INET, SOCK_STREAM, 0)
    val port: Int

    /** Each request whole: head, blank line, body. */
    val requests: List<String> get() = lock.withLock { heard.toList() }

    init {
        port = memScoped {
            val address = alloc<sockaddr_in>()
            address.sin_family = AF_INET.convert()
            address.sin_addr.s_addr = swap32(INADDR_LOOPBACK)
            check(bind(listener, address.ptr.reinterpret(), sizeOf<sockaddr_in>().convert()) == 0)
            check(listen(listener, 16) == 0)
            val size = alloc<socklen_tVar>().apply { value = sizeOf<sockaddr_in>().convert() }
            getsockname(listener, address.ptr.reinterpret(), size.ptr)
            val raw = address.sin_port.toInt()
            ((raw and 0xff) shl 8) or (raw shr 8)
        }
        scope.launch {
            while (true) {
                val fd = accept(listener, null, null)
                if (fd < 0) break
                memScoped {
                    val on = alloc<IntVar>().apply { value = 1 }
                    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, on.ptr, sizeOf<IntVar>().convert())
                }
                lock.withLock { open += fd }
                launch {
                    serve(fd)
                    lock.withLock {
                        open -= fd
                        close(fd)
                    }
                }
            }
        }
    }

    fun stop() {
        if (!scope.isActive) return
        scope.cancel()
        close(listener)
        lock.withLock { open.forEach { shutdown(it, SHUT_RDWR) } }
    }

    private fun serve(fd: Int) {
        while (true) {
            var got = ByteArray(0)
            while ("\r\n\r\n" !in got.decodeToString()) got += read(fd) ?: return
            val head = got.decodeToString().substringBefore("\r\n\r\n")
            val length = Regex("content-length: (\\d+)", RegexOption.IGNORE_CASE).find(head)?.groupValues?.get(1)?.toInt() ?: 0
            while (got.size < head.encodeToByteArray().size + 4 + length) got += read(fd) ?: return
            lock.withLock { heard += got.decodeToString() }
            val path = head.split(' ')[1]
            val key = Regex("sec-websocket-key: (\\S+)", RegexOption.IGNORE_CASE).find(head)?.groupValues?.get(1)
            when {
                path == "/die" -> return
                path == "/stall" -> {
                    if (key == null) write(fd, "HTTP/1.1 200 OK\r\ncontent-length: 9999\r\n\r\n" + "x".repeat(4096))
                    read(fd)
                    return
                }
                path == "/refuse" -> answer(fd, "503 Busy", "", "{\"code\":\"proof_busy\"}".encodeToByteArray())
                path == "/redirect" -> answer(fd, "302 Found", "location: /cookies\r\n", ByteArray(0))
                path == "/gzip" -> answer(fd, "200 OK", "content-encoding: gzip\r\n", Base64.decode(GZIP))
                path == "/big" -> answer(fd, "200 OK", "", ByteArray(BIG))
                key != null -> return socket(fd, path, key)
                else -> answer(fd, "200 OK", "Set-Cookie: a=1; Path=/; Expires=Wed, 09 Jun 2100 10:18:14 GMT\r\nSet-Cookie: b=2; HttpOnly\r\nset-cookie: c=3\r\n", "hi".encodeToByteArray())
            }
        }
    }

    private fun socket(fd: Int, path: String, key: String) {
        val digest = UByteArray(20)
        val text = (key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encodeToByteArray()
        text.usePinned { from -> digest.usePinned { CC_SHA1(from.addressOf(0), text.size.convert(), it.addressOf(0)) } }
        val upgrade = "HTTP/1.1 101 X\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${Base64.encode(digest.asByteArray())}\r\n\r\n"
        if (path == "/burst") {
            val messages = (0 until BURST).map { "m$it".encodeToByteArray() }.fold(ByteArray(0)) { all, m -> all + byteArrayOf(0x81.toByte(), m.size.toByte()) + m }
            write(fd, upgrade.encodeToByteArray() + messages + byteArrayOf(0x88.toByte(), 2, 0x0f, 0xa1.toByte()))
            read(fd)
            return
        }
        write(fd, upgrade)
        // Echo: unmasks each client frame and sends it back.
        var got = ByteArray(0)
        fun take(n: Int): ByteArray? {
            while (got.size < n) got += read(fd) ?: return null
            return got.copyOf(n).also { got = got.copyOfRange(n, got.size) }
        }
        while (true) {
            val (first, second) = take(2) ?: return
            val short = second.toInt() and 0x7f
            val extended = when (short) { 126 -> take(2); 127 -> take(8); else -> ByteArray(0) } ?: return
            val length = if (short < 126) short else extended.fold(0) { n, b -> (n shl 8) or (b.toInt() and 0xff) }
            val mask = take(4) ?: return
            val payload = take(length) ?: return
            val plain = ByteArray(length) { (payload[it].toInt() xor mask[it % 4].toInt()).toByte() }
            write(fd, byteArrayOf(first, short.toByte()) + extended + plain)
            if (first.toInt() and 0x0f == 8) return
        }
    }

    private fun answer(fd: Int, status: String, headers: String, body: ByteArray) =
        write(fd, "HTTP/1.1 $status\r\n${headers}content-length: ${body.size}\r\n\r\n".encodeToByteArray() + body)

    private fun read(fd: Int): ByteArray? {
        val buffer = ByteArray(64 * 1024)
        val n = buffer.usePinned { recv(fd, it.addressOf(0), buffer.size.convert(), 0) }
        return if (n <= 0) null else buffer.copyOf(n.toInt())
    }

    private fun write(fd: Int, text: String) = write(fd, text.encodeToByteArray())

    private fun write(fd: Int, data: ByteArray) {
        var sent = 0
        data.usePinned { while (sent < data.size) sent += send(fd, it.addressOf(sent), (data.size - sent).convert(), 0).toInt().also { n -> if (n <= 0) return } }
    }

    private fun swap32(n: UInt): UInt = (n shl 24) or ((n and 0xff00u) shl 8) or ((n shr 8) and 0xff00u) or (n shr 24)

    companion object {
        const val BURST = 50
        const val BIG = 17 shl 20
        const val GZIP = "H4sIAAAAAAAA/8tIzcnJV8hAkACAiPnlEQAAAA=="
    }
}
