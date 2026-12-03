package vitapmate.host

import android.content.Context
import android.os.Build
import android.security.NetworkSecurityPolicy
import java.io.EOFException
import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import javax.net.ssl.SSLException
import javax.net.ssl.SSLHandshakeException
import javax.net.ssl.SSLSocketFactory
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.ConvexSocket
import vitapmate.core.ConvexSocketListener
import vitapmate.core.Header
import vitapmate.core.NetPort
import vitapmate.core.ProofFrame
import vitapmate.core.ProofOpened
import vitapmate.core.ProofSocket
import vitapmate.core.TransportException
import vitapmate.core.UdpSocket
import vitapmate.data.PROOF_IDLE_MS
import vitapmate.data.Refused
import vitapmate.data.SocketEvents
import vitapmate.data.WebSocket

/** The server's sockets run here: each one's reader and writer, on the IO pool. */
private val sockets = CoroutineScope(SupervisorJob() + Dispatchers.IO)

private val platformTls get() = SSLSocketFactory.getDefault() as SSLSocketFactory
private val platformCleartext: (String) -> Boolean get() = NetworkSecurityPolicy.getInstance()::isCleartextTrafficPermitted

/**
 * Android [NetPort] combining [AndroidHttp] / [AndroidHttpEngine], RFC 6455 [WebSocket]s for
 * Convex and account proofs, and [AndroidUdp].
 */
class AndroidNetPort internal constructor(
    private val http: HttpClient,
    private val udp: AndroidUdp?,
    private val scope: CoroutineScope,
    private val tls: SSLSocketFactory,
    private val cleartext: (String) -> Boolean,
) : NetPort {
    constructor(context: Context, useHttpEngine: Boolean, inspectTraffic: Boolean) : this(
        http = if (useHttpEngine && !inspectTraffic && Build.VERSION.SDK_INT >= 34) {
            AndroidHttpEngine(context)
        } else {
            androidHttpFor(context, inspectTraffic)
        },
        udp = AndroidUdp(context),
        scope = sockets,
        tls = platformTls,
        cleartext = platformCleartext,
    )

    internal constructor(
        scope: CoroutineScope,
        tls: SSLSocketFactory,
        cleartext: (String) -> Boolean,
    ) : this(AndroidHttp(null, emptyList()), null, scope, tls, cleartext)

    override suspend fun httpSend(request: vitapmate.core.HttpRequest): vitapmate.core.HttpResponse =
        http.send(request)

    override fun wsOpen(url: String, listener: ConvexSocketListener): ConvexSocket {
        val events = object : SocketEvents {
            override fun opened() = listener.onOpen()
            override fun text(text: String) = listener.onText(text)
            override fun closed(reason: String, refused: Refused?) = listener.onClosed(reason)
        }
        return WebSocket(url, events, scope, tls, cleartext).also { it.start() }
    }

    override suspend fun proofWsOpen(url: String, headers: List<Header>, timeoutMs: UInt): ProofOpened {
        val inbox = Channel<ProofFrame>(Channel.UNLIMITED)
        // The upgrade's status: 101 opened, 0 never answered (see failure), else refused.
        val upgrade = CompletableDeferred<Refused>()
        var failure = ""
        val events = object : SocketEvents {
            override fun opened() {
                upgrade.complete(Refused(SWITCHING))
            }
            override fun text(text: String) {
                inbox.trySend(ProofFrame.Text(text))
            }
            override fun binary(data: ByteArray) {
                inbox.trySend(ProofFrame.Binary(data))
            }
            override fun closed(reason: String, refused: Refused?) {
                failure = reason
                upgrade.complete(refused ?: Refused(0))
                inbox.close()
            }
        }
        val socket = WebSocket(url, events, scope, tls, cleartext, headers.map { it.name to it.value }, PROOF_IDLE_MS)
        socket.start()
        val answer = withTimeoutOrNull(timeoutMs.toLong()) { upgrade.await() }
            ?: run {
                socket.disconnect()
                throw TransportException.Timeout("upgrade")
            }
        return when {
            answer.code == SWITCHING -> ProofOpened.Open(ProofSocketOver(socket, inbox))
            answer.code != 0 -> ProofOpened.Refused(answer.code.toUShort(), answer.body)
            failure in UNREACHABLE -> throw TransportException.Connect(failure)
            else -> throw TransportException.Other(failure)
        }
    }

    override fun udpOpen(): UdpSocket = checkNotNull(udp) { "UDP not configured" }.open()

    override suspend fun udpResolve(host: String, timeoutMs: UInt): List<String> =
        udp?.resolve(host, timeoutMs) ?: emptyList()

    private class ProofSocketOver(private val socket: WebSocket, private val inbox: Channel<ProofFrame>) : ProofSocket {
        override suspend fun send(data: ByteArray) {
            if (!socket.sendBinary(data)) throw TransportException.Other("closed")
        }

        override suspend fun receive(): ProofFrame? = inbox.receiveCatching().getOrNull()

        override fun shutdown() {
            socket.disconnect()
            inbox.close()
        }
    }

    private companion object {
        const val SWITCHING = 101
        /** Failures that mean the network (a dropped link, a captive portal's TLS), shown as offline. */
        val UNREACHABLE = setOf(
            ConnectException::class, UnknownHostException::class, NoRouteToHostException::class, SocketException::class,
            SocketTimeoutException::class, EOFException::class, SSLException::class, SSLHandshakeException::class,
        ).map { it.java.simpleName }.toSet()
    }
}
