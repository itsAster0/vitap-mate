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
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong
import javax.net.ssl.SSLException
import javax.net.ssl.SSLHandshakeException
import javax.net.ssl.SSLSocketFactory
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.Core
import vitapmate.core.HttpResponse
import vitapmate.core.NetPort
import vitapmate.core.ProofOpened
import vitapmate.core.TransportException
import vitapmate.data.PROOF_IDLE_MS
import vitapmate.data.Refused
import vitapmate.data.SocketEvents
import vitapmate.data.WebSocket
import vitapmate.domain.Datagram
import vitapmate.domain.Header
import vitapmate.domain.HttpRequest
import vitapmate.domain.ProofFrame

/** The server's sockets run here: each one's reader and writer, on the IO pool. */
private val sockets = CoroutineScope(SupervisorJob() + Dispatchers.IO)

private val platformTls get() = SSLSocketFactory.getDefault() as SSLSocketFactory
private val platformCleartext: (String) -> Boolean get() = NetworkSecurityPolicy.getInstance()::isCleartextTrafficPermitted

internal interface WsSink {
    fun onOpen(id: ULong)
    fun onText(id: ULong, text: String)
    fun onClosed(id: ULong, reason: String)
}

/**
 * Android [NetPort] combining [AndroidHttp] / [AndroidHttpEngine], RFC 6455 [WebSocket]s for
 * Convex and account proofs, and [AndroidUdp]. All sockets cross FFI as opaque [ULong] handle IDs.
 */
class AndroidNetPort internal constructor(
    private val http: HttpClient,
    private val udp: AndroidUdp?,
    private val scope: CoroutineScope,
    private val tls: SSLSocketFactory,
    private val cleartext: (String) -> Boolean,
) : NetPort {
    private val wsSockets = ConcurrentHashMap<ULong, WebSocket>()
    private val wsLock = Any()
    private val pendingWsEvents = ArrayDeque<WsEvent>()
    private var wsSink: WsSink? = null
    private var drainingWs = false

    private val nextProofId = AtomicLong(0L)
    private val proofSockets = ConcurrentHashMap<ULong, ProofSocketState>()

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

    /**
     * Attaches [core] to receive incoming Convex WebSocket events, flushing any events buffered
     * before [Core] construction returned.
     */
    fun attach(core: Core) = attach(
        object : WsSink {
            override fun onOpen(id: ULong) = core.wsOnOpen(id)
            override fun onText(id: ULong, text: String) = core.wsOnText(id, text)
            override fun onClosed(id: ULong, reason: String) = core.wsOnClosed(id, reason)
        },
    )

    internal fun attach(sink: WsSink) {
        synchronized(wsLock) {
            wsSink = sink
            if (drainingWs || pendingWsEvents.isEmpty()) return
            drainingWs = true
        }
        drainPendingWs(sink)
    }

    private fun emitWs(event: WsEvent) {
        val sink = synchronized(wsLock) {
            val current = wsSink
            if (current == null || drainingWs) {
                pendingWsEvents.addLast(event)
                return
            }
            current
        }
        deliverWs(sink, event)
    }

    private fun drainPendingWs(sink: WsSink) {
        while (true) {
            val next = synchronized(wsLock) {
                val item = pendingWsEvents.removeFirstOrNull()
                if (item == null) {
                    drainingWs = false
                    return
                }
                item
            }
            deliverWs(sink, next)
        }
    }

    private fun deliverWs(sink: WsSink, event: WsEvent) = when (event) {
        is WsEvent.Open -> sink.onOpen(event.id)
        is WsEvent.Text -> sink.onText(event.id, event.text)
        is WsEvent.Closed -> sink.onClosed(event.id, event.reason)
    }

    override suspend fun httpSend(request: HttpRequest): HttpResponse = http.send(request)

    override fun wsOpen(id: ULong, url: String) {
        lateinit var socket: WebSocket
        val events = object : SocketEvents {
            override fun opened() = emitWs(WsEvent.Open(id))
            override fun text(text: String) = emitWs(WsEvent.Text(id, text))
            override fun closed(reason: String, refused: Refused?) {
                wsSockets.remove(id, socket)
                emitWs(WsEvent.Closed(id, reason))
            }
        }
        socket = WebSocket(url, events, scope, tls, cleartext)
        wsSockets[id] = socket
        socket.start()
    }

    override fun wsSend(id: ULong, text: String): Boolean = wsSockets[id]?.send(text) ?: false

    override fun wsDisconnect(id: ULong) {
        wsSockets[id]?.disconnect()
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
            answer.code == SWITCHING -> {
                val id = nextProofId.incrementAndGet().toULong()
                proofSockets[id] = ProofSocketState(socket, inbox)
                ProofOpened.Open(id)
            }
            answer.code != 0 -> ProofOpened.Refused(answer.code.toUShort(), answer.body)
            failure in UNREACHABLE -> throw TransportException.Connect(failure)
            else -> throw TransportException.Other(failure)
        }
    }

    override suspend fun proofWsSend(id: ULong, data: ByteArray) {
        val state = proofSockets[id] ?: throw TransportException.Other("closed")
        if (!state.socket.sendBinary(data)) throw TransportException.Other("closed")
    }

    override suspend fun proofWsReceive(id: ULong): ProofFrame? {
        val state = proofSockets[id] ?: return null
        return state.inbox.receiveCatching().getOrNull()
    }

    override fun proofWsShutdown(id: ULong) {
        val state = proofSockets.remove(id) ?: return
        state.socket.disconnect()
        state.inbox.close()
    }

    override fun udpOpen(): ULong = checkNotNull(udp) { "UDP not configured" }.open()

    override suspend fun udpSend(id: ULong, ip: String, port: UShort, data: ByteArray) =
        checkNotNull(udp) { "UDP not configured" }.send(id, ip, port, data)

    override suspend fun udpReceive(id: ULong, timeoutMs: UInt): Datagram? =
        checkNotNull(udp) { "UDP not configured" }.receive(id, timeoutMs)

    override fun udpShutdown(id: ULong) {
        udp?.shutdown(id)
    }

    override suspend fun udpResolve(host: String, timeoutMs: UInt): List<String> =
        udp?.resolve(host, timeoutMs) ?: emptyList()

    private class ProofSocketState(val socket: WebSocket, val inbox: Channel<ProofFrame>)

    private sealed interface WsEvent {
        val id: ULong
        class Open(override val id: ULong) : WsEvent
        class Text(override val id: ULong, val text: String) : WsEvent
        class Closed(override val id: ULong, val reason: String) : WsEvent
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
