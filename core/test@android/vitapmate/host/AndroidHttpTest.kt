package vitapmate.host

import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.ServerSocket
import kotlin.concurrent.thread
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.runBlocking
import vitapmate.core.Header
import vitapmate.core.HttpRequest

class AndroidHttpTest {
    private fun captureUserAgent(headers: List<Header>): String? {
        ServerSocket(0, 1, InetAddress.getLoopbackAddress()).use { server ->
            var seen: String? = null
            val worker = thread(isDaemon = true) {
                server.accept().use { socket ->
                    val reader = BufferedReader(InputStreamReader(socket.getInputStream()))
                    while (true) {
                        val line = reader.readLine() ?: break
                        if (line.isEmpty()) break
                        val colon = line.indexOf(':')
                        if (colon > 0 && line.substring(0, colon).equals("user-agent", ignoreCase = true)) {
                            seen = line.substring(colon + 1).trim()
                        }
                    }
                    socket.getOutputStream().write(
                        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".toByteArray(),
                    )
                }
            }
            val client = AndroidHttp(inspectProxy = null, inspectCas = emptyList())
            val response = runBlocking {
                client.send(
                    HttpRequest(
                        method = "GET",
                        url = "http://127.0.0.1:${server.localPort}/test",
                        headers = headers,
                        body = ByteArray(0),
                        timeoutMs = 5_000u,
                        connectTimeoutMs = 5_000u,
                        downloadTo = null,
                    ),
                )
            }
            worker.join(5_000)
            assertEquals(200u.toUShort(), response.status)
            return seen
        }
    }

    @Test
    fun `sets generic default user-agent when request omits one`() {
        assertEquals(DEFAULT_USER_AGENT, captureUserAgent(emptyList()))
    }

    @Test
    fun `preserves explicit user-agent header`() {
        val custom = "Dart/3.10 (dart:io)"
        assertEquals(custom, captureUserAgent(listOf(Header("user-agent", custom))))
    }
}
