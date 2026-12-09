@file:OptIn(BetaInteropApi::class, ExperimentalForeignApi::class, ExperimentalAtomicApi::class)

package vitapmate.host

import kotlin.concurrent.Volatile
import kotlin.concurrent.atomics.AtomicInt
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import kotlin.concurrent.atomics.decrementAndFetch
import kotlin.concurrent.atomics.incrementAndFetch
import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.CPointer
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.alloc
import kotlinx.cinterop.convert
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.readBytes
import kotlinx.cinterop.usePinned
import kotlinx.cinterop.value
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import platform.CoreFoundation.CFArrayAppendValue
import platform.CoreFoundation.CFArrayCreateMutable
import platform.CoreFoundation.CFDataRef
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFStringRef
import platform.CoreFoundation.kCFTypeArrayCallBacks
import platform.Foundation.CFBridgingRetain
import platform.Foundation.HTTPBody
import platform.Foundation.HTTPMethod
import platform.Foundation.HTTPShouldHandleCookies
import platform.Foundation.NSData
import platform.Foundation.NSDataBase64DecodingIgnoreUnknownCharacters
import platform.Foundation.NSError
import platform.Foundation.NSHTTPURLResponse
import platform.Foundation.NSLock
import platform.Foundation.NSMutableData
import platform.Foundation.NSMutableURLRequest
import platform.Foundation.NSOperationQueue
import platform.Foundation.NSPOSIXErrorDomain
import platform.Foundation.NSURL
import platform.Foundation.NSURLAuthenticationChallenge
import platform.Foundation.NSURLAuthenticationMethodServerTrust
import platform.Foundation.NSURLCredential
import platform.Foundation.NSURLErrorCallIsActive
import platform.Foundation.NSURLErrorCannotConnectToHost
import platform.Foundation.NSURLErrorCannotFindHost
import platform.Foundation.NSURLErrorClientCertificateRequired
import platform.Foundation.NSURLErrorDNSLookupFailed
import platform.Foundation.NSURLErrorDataNotAllowed
import platform.Foundation.NSURLErrorDomain
import platform.Foundation.NSURLErrorInternationalRoamingOff
import platform.Foundation.NSURLErrorNetworkConnectionLost
import platform.Foundation.NSURLErrorNotConnectedToInternet
import platform.Foundation.NSURLErrorSecureConnectionFailed
import platform.Foundation.NSURLErrorTimedOut
import platform.Foundation.NSURLRequest
import platform.Foundation.NSURLRequestReloadIgnoringLocalCacheData
import platform.Foundation.NSURLResponse
import platform.Foundation.NSURLSession
import platform.Foundation.NSURLSessionAuthChallengeDisposition
import platform.Foundation.NSURLSessionAuthChallengePerformDefaultHandling
import platform.Foundation.NSURLSessionAuthChallengeUseCredential
import platform.Foundation.NSURLSessionConfiguration
import platform.Foundation.NSURLSessionDataDelegateProtocol
import platform.Foundation.NSURLSessionDataTask
import platform.Foundation.NSURLSessionDelegateProtocol
import platform.Foundation.NSURLSessionResponseAllow
import platform.Foundation.NSURLSessionResponseCancel
import platform.Foundation.NSURLSessionResponseDisposition
import platform.Foundation.NSURLSessionTask
import platform.Foundation.NSURLSessionTaskStateRunning
import platform.Foundation.NSURLSessionWebSocketDelegateProtocol
import platform.Foundation.NSURLSessionWebSocketMessage
import platform.Foundation.NSURLSessionWebSocketTask
import platform.Foundation.addValue
import platform.Foundation.appendData
import platform.Foundation.create
import platform.Foundation.credentialForTrust
import platform.Foundation.dataWithBytes
import platform.Foundation.serverTrust
import platform.Foundation.setValue
import platform.Security.SecCertificateCreateWithData
import platform.Security.SecCertificateRef
import platform.Security.SecPolicyCreateSSL
import platform.Security.SecTrustCreateWithCertificates
import platform.Security.SecTrustEvaluateWithError
import platform.Security.SecTrustGetCertificateAtIndex
import platform.Security.SecTrustGetCertificateCount
import platform.Security.SecTrustRef
import platform.Security.SecTrustRefVar
import platform.Security.SecTrustSetNetworkFetchAllowed
import platform.darwin.NSObject
import platform.posix.FILE
import platform.posix.fclose
import platform.posix.fopen
import platform.posix.fwrite
import platform.posix.remove
import vitapmate.core.Core
import vitapmate.core.Header
import vitapmate.core.HttpRequest
import vitapmate.core.HttpResponse
import vitapmate.core.NetPort
import vitapmate.core.ProofFrame
import vitapmate.core.ProofOpened
import vitapmate.core.TransportError
import vitapmate.core.vtopIntermediateCa

/** Cap on in-memory HTTP responses (when not streaming to `downloadTo`). */
private const val MAX_IN_MEMORY_BODY_BYTES = 16 shl 20

/** Silence allowed on a request when Rust leaves `timeoutMs == 0u`. */
private const val DEFAULT_READ_TIMEOUT_S = 30.0

/** The whole WebSocket upgrade; NSURLSession stops counting once the socket is open. */
private const val UPGRADE_TIMEOUT_S = 20.0

/** The largest messages read (NSURLSession's own limit is 1 MB): Convex snapshots, proof frames. */
private const val MAX_MESSAGE = 64 shl 20
private const val PROOF_MAX_MESSAGE = 512 shl 10

private const val MAX_QUEUED_SENDS = 256
private const val PROOF_INBOX_CAPACITY = 256
private const val SWITCHING = 101
private const val CLOSE_NORMAL = 1000L

/** For requests without one, so CFNetwork doesn't send the app's name and version. */
private const val DEFAULT_USER_AGENT =
    "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1"

internal interface WsSink {
    fun onOpen(id: ULong)
    fun onText(id: ULong, text: String)
    fun onClosed(id: ULong, reason: String)
}

/**
 * iOS [NetPort] over NSURLSession: single-hop HTTP, the Convex socket and the account proof's.
 * Cleartext is up to the app's ATS settings. The system proxy is ignored unless [inspectTraffic]
 * (Developer → Inspect Traffic). Logs nothing: Rust logs each request without secrets.
 */
class IosNetPort(private val inspectTraffic: Boolean = false) : NetPort {
    private val http = HttpDelegate()
    private val httpSession = session(http, null)

    // Held until [attach], so events that beat Core's constructor wait here, in order.
    private val convexQueue = NSOperationQueue().apply {
        maxConcurrentOperationCount = 1
        suspended = true
    }
    private val convex = SocketDelegate()
    private val convexSession = session(convex, convexQueue)
    private val proof = SocketDelegate()
    private val proofSession = session(proof, null)

    @Volatile private var sink: WsSink? = null
    private val lock = NSLock()
    private val convexSockets = HashMap<ULong, Socket>()
    private val proofSockets = HashMap<ULong, ProofSocket>()
    private var lastProofId = 0uL

    /** Delivers Convex socket events to [core], the ones from before this call first. */
    fun attach(core: Core) = attach(
        object : WsSink {
            override fun onOpen(id: ULong) = core.wsOnOpen(id)
            override fun onText(id: ULong, text: String) = core.wsOnText(id, text)
            override fun onClosed(id: ULong, reason: String) = core.wsOnClosed(id, reason)
        },
    )

    internal fun attach(sink: WsSink) {
        this.sink = sink
        convexQueue.suspended = false
    }

    // Runs inside an Objective-C block, where a throw (a closed Core) would end the process.
    private fun emit(event: WsSink.() -> Unit) {
        runCatching { sink?.event() }
    }

    override suspend fun httpSend(request: HttpRequest): HttpResponse {
        val exchange = Exchange(request.downloadTo)
        val task = httpSession.dataTaskWithRequest(urlRequest(request))
        http.start(task, exchange)
        suspend fun answer(): HttpResponse = try {
            val (status, headers) = exchange.done.await()
            HttpResponse(status.toUShort(), headers, request.url, exchange.body.toByteArray(), exchange.saved.takeIf { request.downloadTo != null })
        } catch (e: Throwable) {
            // Wait for the last write: a retry may use the same file.
            task.cancel()
            withContext(NonCancellable) { exchange.done.join() }
            if (exchange.file != null) remove(request.downloadTo)
            throw e
        }
        if (request.timeoutMs == 0u) return answer()
        return withTimeoutOrNull(request.timeoutMs.toLong()) { answer() }
            ?: throw TransportError.Timeout("timed out after ${request.timeoutMs} ms")
    }

    // shortcut: NSURLSession has no connect timeout, so connectTimeoutMs is unused and timeoutMs
    // bounds a dead network; move to Network.framework if that wait is too long.
    private fun urlRequest(request: HttpRequest): NSURLRequest {
        val url = NSURL.URLWithString(request.url)?.takeIf { it.scheme?.lowercase() in setOf("http", "https") }
            ?: throw TransportError.Other("bad URL")
        val seconds = if (request.timeoutMs == 0u) DEFAULT_READ_TIMEOUT_S else request.timeoutMs.toDouble() / 1000
        return urlRequest(url, request.headers, seconds).apply {
            HTTPMethod = request.method
            if (request.method != "GET" && request.method != "HEAD") HTTPBody = request.body.toNSData()
        }
    }

    override fun wsOpen(id: ULong, url: String) {
        val events = object : SocketEvents {
            override fun opened() = emit { onOpen(id) }
            override fun received(frame: ProofFrame) {
                if (frame is ProofFrame.Text) emit { onText(id, frame.text) }
            }
            override fun closed(end: SocketEnd) {
                lock.withLock { convexSockets.remove(id) }
                emit { onClosed(id, end.reason) }
            }
        }
        val task = socketTask(convexSession, url, emptyList(), UPGRADE_TIMEOUT_S, MAX_MESSAGE)
            ?: return convexQueue.addOperationWithBlock { events.closed(SocketEnd("bad URL")) }
        lock.withLock { convexSockets[id] = Socket(task) }
        convex.start(task, events)
    }

    override fun wsSend(id: ULong, text: String): Boolean =
        lock.withLock { convexSockets[id] }?.send(NSURLSessionWebSocketMessage(text)) ?: false

    override fun wsDisconnect(id: ULong) {
        lock.withLock { convexSockets[id] }?.disconnect()
    }

    override suspend fun proofWsOpen(url: String, headers: List<Header>, timeoutMs: UInt): ProofOpened {
        val task = socketTask(proofSession, url, headers, timeoutMs.toDouble() / 1000, PROOF_MAX_MESSAGE)
            ?: throw TransportError.Other("bad URL")
        val socket = Socket(task)
        val inbox = Channel<ProofFrame>(PROOF_INBOX_CAPACITY)
        val upgrade = CompletableDeferred<ProofOpened>()
        val id = lock.withLock {
            (++lastProofId).also { proofSockets[it] = ProofSocket(socket, inbox) }
        }
        val events = object : SocketEvents {
            override fun opened() {
                upgrade.complete(ProofOpened.Open(id))
            }
            override fun received(frame: ProofFrame) {
                if (!inbox.trySend(frame).isSuccess) socket.disconnect()
            }
            override fun closed(end: SocketEnd) {
                inbox.close()
                // NSURLSession drops a refused upgrade's body, so Rust shows its general message.
                if (end.refused != null) upgrade.complete(ProofOpened.Refused(end.refused.toUShort(), ByteArray(0)))
                else upgrade.completeExceptionally(end.error ?: TransportError.Other(end.reason))
            }
        }
        proof.start(task, events)
        var answer: ProofOpened? = null
        try {
            answer = withTimeoutOrNull(timeoutMs.toLong()) { upgrade.await() } ?: throw TransportError.Timeout("upgrade")
            return answer
        } finally {
            if (answer !is ProofOpened.Open) proofWsShutdown(id)
        }
    }

    override suspend fun proofWsSend(id: ULong, frame: ProofFrame) {
        val message = when (frame) {
            is ProofFrame.Binary -> NSURLSessionWebSocketMessage(frame.data.toNSData())
            is ProofFrame.Text -> NSURLSessionWebSocketMessage(frame.text)
        }
        if (lock.withLock { proofSockets[id] }?.socket?.send(message) != true) throw TransportError.Other("closed")
    }

    /** Frames that arrived before the close are still read; Rust always ends with [proofWsShutdown]. */
    override suspend fun proofWsReceive(id: ULong): ProofFrame? =
        lock.withLock { proofSockets[id] }?.inbox?.receiveCatching()?.getOrNull()

    override fun proofWsShutdown(id: ULong) {
        val closing = lock.withLock { proofSockets.remove(id) } ?: return
        closing.socket.disconnect()
        closing.inbox.close()
    }

    private fun session(delegate: NSURLSessionDelegateProtocol, queue: NSOperationQueue?): NSURLSession {
        val config = NSURLSessionConfiguration.ephemeralSessionConfiguration().apply {
            // Rust keeps the cookies; an ephemeral session would still replay them from memory.
            HTTPCookieStorage = null
            HTTPShouldSetCookies = false
            URLCache = null
            URLCredentialStorage = null
            requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData
            if (!inspectTraffic) connectionProxyDictionary = emptyMap<Any?, Any?>()
        }
        return NSURLSession.sessionWithConfiguration(config, delegate, queue)
    }

    private class ProofSocket(val socket: Socket, val inbox: Channel<ProofFrame>)
}

private fun urlRequest(url: NSURL, headers: List<Header>, timeoutS: Double) = NSMutableURLRequest(url).apply {
    setTimeoutInterval(timeoutS)
    HTTPShouldHandleCookies = false
    headers.forEach { addValue(it.value, forHTTPHeaderField = it.name) }
    if (headers.none { it.name.equals("user-agent", ignoreCase = true) }) setValue(DEFAULT_USER_AGENT, forHTTPHeaderField = "User-Agent")
}

// --- HTTP -----------------------------------------------------------------------------------------

private class Exchange(val downloadTo: String?) {
    val done = CompletableDeferred<Pair<Long, List<Header>>>()
    val body = NSMutableData()
    var file: CPointer<FILE>? = null
    var saved = 0uL
    var failure: TransportError? = null
}

/** One hop per task, on the session's serial queue: follows no redirect, writes downloads straight to disk. */
private class HttpDelegate : NSObject(), NSURLSessionDataDelegateProtocol {
    private val lock = NSLock()
    private val exchanges = HashMap<ULong, Exchange>()

    fun start(task: NSURLSessionTask, exchange: Exchange) {
        lock.withLock { exchanges[task.taskIdentifier] = exchange }
        task.resume()
    }

    private fun exchange(task: NSURLSessionTask) = lock.withLock { exchanges[task.taskIdentifier] }

    override fun URLSession(
        session: NSURLSession,
        task: NSURLSessionTask,
        willPerformHTTPRedirection: NSHTTPURLResponse,
        newRequest: NSURLRequest,
        completionHandler: (NSURLRequest?) -> Unit,
    ) = completionHandler(null)

    override fun URLSession(
        session: NSURLSession,
        task: NSURLSessionTask,
        didReceiveChallenge: NSURLAuthenticationChallenge,
        completionHandler: (NSURLSessionAuthChallengeDisposition, NSURLCredential?) -> Unit,
    ) {
        val space = didReceiveChallenge.protectionSpace
        val trust = space.serverTrust.takeIf { space.authenticationMethod == NSURLAuthenticationMethodServerTrust }
        val completed = trust?.let { completedTrust(it, space.host) }
            ?: return completionHandler(NSURLSessionAuthChallengePerformDefaultHandling, null)
        completionHandler(NSURLSessionAuthChallengeUseCredential, NSURLCredential.credentialForTrust(completed))
        CFRelease(completed)
    }

    override fun URLSession(
        session: NSURLSession,
        dataTask: NSURLSessionDataTask,
        didReceiveResponse: NSURLResponse,
        completionHandler: (NSURLSessionResponseDisposition) -> Unit,
    ) {
        val exchange = exchange(dataTask)
        if (exchange?.downloadTo != null) {
            exchange.file = fopen(exchange.downloadTo, "wb")
            if (exchange.file == null) {
                exchange.failure = TransportError.Other("download file not opened")
                return completionHandler(NSURLSessionResponseCancel)
            }
        }
        completionHandler(NSURLSessionResponseAllow)
    }

    override fun URLSession(session: NSURLSession, dataTask: NSURLSessionDataTask, didReceiveData: NSData) {
        val exchange = exchange(dataTask)?.takeIf { it.failure == null } ?: return
        val file = exchange.file
        exchange.failure = when {
            file != null -> {
                exchange.saved += didReceiveData.length
                TransportError.Other("download not written")
                    .takeIf { fwrite(didReceiveData.bytes, 1u, didReceiveData.length, file) != didReceiveData.length }
            }
            exchange.body.length + didReceiveData.length > MAX_IN_MEMORY_BODY_BYTES.toULong() ->
                TransportError.Other("response body exceeds $MAX_IN_MEMORY_BODY_BYTES bytes")
            else -> {
                exchange.body.appendData(didReceiveData)
                null
            }
        }
        if (exchange.failure != null) dataTask.cancel()
    }

    override fun URLSession(session: NSURLSession, task: NSURLSessionTask, didCompleteWithError: NSError?) {
        val exchange = lock.withLock { exchanges.remove(task.taskIdentifier) } ?: return
        if (exchange.file?.let(::fclose) ?: 0 != 0) exchange.failure = exchange.failure ?: TransportError.Other("download not written")
        val response = task.response as? NSHTTPURLResponse
        val failure = exchange.failure ?: didCompleteWithError?.let(::transportError)
        when {
            failure != null -> exchange.done.completeExceptionally(failure)
            response == null -> exchange.done.completeExceptionally(TransportError.Other("no response"))
            else -> exchange.done.complete(response.statusCode to responseHeaders(response.allHeaderFields))
        }
    }
}

/** A comma that starts another cookie, not the one inside `Expires=Wed, 09 Jun 2027`. */
private val NEXT_COOKIE = Regex(",\\s*(?=[^;,=\\s]+=)")

/**
 * NSHTTPURLResponse joins repeated headers with commas: gives each `Set-Cookie` back on its own.
 * The body comes inflated, so a compressed one's encoding and length go.
 */
internal fun responseHeaders(fields: Map<Any?, *>): List<Header> {
    val headers = fields.map { (name, value) -> Header("$name", "$value") }
    val inflated = headers.any { it.name.equals("content-encoding", ignoreCase = true) }
    return headers.flatMap { header ->
        when (header.name.lowercase()) {
            "set-cookie" -> header.value.split(NEXT_COOKIE).map { Header(header.name, it) }
            "content-encoding", "content-length" -> if (inflated) emptyList() else listOf(header)
            else -> listOf(header)
        }
    }
}

/**
 * Same split as Android's: what never reached a server, or lost it, is Connect (Rust retries that
 * once unless the request is non-idempotent). Codes only: an NSError's text can quote the URL.
 */
internal fun transportError(error: NSError): TransportError {
    val reason = "${error.domain} ${error.code}"
    return when {
        error.domain == NSPOSIXErrorDomain -> TransportError.Connect(reason)
        error.domain != NSURLErrorDomain -> TransportError.Other(reason)
        error.code == NSURLErrorTimedOut -> TransportError.Timeout(reason)
        error.code in UNREACHABLE || error.code in TLS_FAILURES -> TransportError.Connect(reason)
        else -> TransportError.Other(reason)
    }
}

private val TLS_FAILURES = NSURLErrorClientCertificateRequired..NSURLErrorSecureConnectionFailed
private val UNREACHABLE = setOf(
    NSURLErrorCannotFindHost, NSURLErrorCannotConnectToHost, NSURLErrorNetworkConnectionLost, NSURLErrorDNSLookupFailed,
    NSURLErrorNotConnectedToInternet, NSURLErrorInternationalRoamingOff, NSURLErrorCallIsActive, NSURLErrorDataNotAllowed,
)

// --- TLS ------------------------------------------------------------------------------------------

/** The intermediate VTOP sometimes leaves out of its chain. Lives as long as the process. */
internal val vtopIntermediate: SecCertificateRef? by lazy {
    val base64 = vtopIntermediateCa().lineSequence().filterNot { it.startsWith("-----") }.joinToString("")
    NSData.create(base64, NSDataBase64DecodingIgnoreUnknownCharacters)?.let(::certificate)
}

internal fun certificate(der: NSData): SecCertificateRef? {
    val data = CFBridgingRetain(der)
    @Suppress("UNCHECKED_CAST")
    return SecCertificateCreateWithData(null, data as CFDataRef?).also { CFRelease(data) }
}

/**
 * For a server whose chain the phone can't finish: a new trust with VTOP's intermediate added, if
 * that verifies (the caller releases it). It is only ever an intermediate, never a root. Null
 * leaves the server to the system's usual check.
 */
internal fun completedTrust(trust: SecTrustRef, host: String): SecTrustRef? {
    // Without fetching, or a missing intermediate would wait on the network here.
    SecTrustSetNetworkFetchAllowed(trust, false)
    val complete = SecTrustEvaluateWithError(trust, null)
    val sent = (0 until SecTrustGetCertificateCount(trust)).map { SecTrustGetCertificateAtIndex(trust, it) }
    SecTrustSetNetworkFetchAllowed(trust, true)
    if (complete) return null
    val intermediate = vtopIntermediate ?: return null
    val chain = CFArrayCreateMutable(null, 0, kCFTypeArrayCallBacks.ptr)
    (sent + intermediate).forEach { CFArrayAppendValue(chain, it) }
    val name = CFBridgingRetain(host)
    @Suppress("UNCHECKED_CAST")
    val policy = SecPolicyCreateSSL(true, name as CFStringRef?)
    return memScoped {
        val out = alloc<SecTrustRefVar>()
        SecTrustCreateWithCertificates(chain, policy, out.ptr)
        listOf(chain, name, policy).forEach { CFRelease(it) }
        val completed = out.value ?: return null
        SecTrustSetNetworkFetchAllowed(completed, false)
        if (SecTrustEvaluateWithError(completed, null)) return completed
        CFRelease(completed)
        null
    }
}

// --- WebSocket ------------------------------------------------------------------------------------

/** How a socket ended: [refused] is the HTTP status that came instead of an upgrade. */
internal class SocketEnd(val reason: String, val refused: Long? = null, val error: TransportError? = null)

private interface SocketEvents {
    fun opened()
    fun received(frame: ProofFrame)
    fun closed(end: SocketEnd)
}

private class Socket(private val task: NSURLSessionWebSocketTask) {
    private val queued = AtomicInt(0)

    // The task's own state changes a moment after a cancel.
    @Volatile private var closing = false

    /** Queues [message]; false once closing, or when a stalled peer has too many waiting. */
    fun send(message: NSURLSessionWebSocketMessage): Boolean {
        if (closing || task.state != NSURLSessionTaskStateRunning) return false
        if (queued.incrementAndFetch() > MAX_QUEUED_SENDS) {
            queued.decrementAndFetch()
            return false
        }
        task.sendMessage(message) { queued.decrementAndFetch() }
        return true
    }

    fun disconnect() {
        closing = true
        task.cancelWithCloseCode(CLOSE_NORMAL, null)
    }
}

/** Null for a URL NSURLSession would throw an Objective-C exception at. */
private fun socketTask(session: NSURLSession, url: String, headers: List<Header>, timeoutS: Double, maxMessage: Int): NSURLSessionWebSocketTask? {
    val parsed = NSURL.URLWithString(url)?.takeIf { it.scheme?.lowercase() in setOf("ws", "wss") && it.host != null } ?: return null
    return session.webSocketTaskWithRequest(urlRequest(parsed, headers, timeoutS)).apply { maximumMessageSize = maxMessage.convert() }
}

/** Calls each socket's [SocketEvents] on the session's serial queue: opened, frames in order, one closed. */
private class SocketDelegate : NSObject(), NSURLSessionWebSocketDelegateProtocol {
    private val lock = NSLock()
    private val sockets = HashMap<ULong, SocketEvents>()

    fun start(task: NSURLSessionWebSocketTask, events: SocketEvents) {
        lock.withLock { sockets[task.taskIdentifier] = events }
        receive(task, events)
        task.resume()
    }

    private fun receive(task: NSURLSessionWebSocketTask, events: SocketEvents) {
        task.receiveMessageWithCompletionHandler { message, _ ->
            // On a failure the task completes, which closes the socket.
            if (message == null) return@receiveMessageWithCompletionHandler
            val text = message.string
            events.received(if (text != null) ProofFrame.Text(text) else ProofFrame.Binary(message.data?.toByteArray() ?: ByteArray(0)))
            receive(task, events)
        }
    }

    override fun URLSession(session: NSURLSession, webSocketTask: NSURLSessionWebSocketTask, didOpenWithProtocol: String?) {
        lock.withLock { sockets[webSocketTask.taskIdentifier] }?.opened()
    }

    override fun URLSession(
        session: NSURLSession,
        task: NSURLSessionTask,
        willPerformHTTPRedirection: NSHTTPURLResponse,
        newRequest: NSURLRequest,
        completionHandler: (NSURLRequest?) -> Unit,
    ) = completionHandler(null)

    override fun URLSession(session: NSURLSession, task: NSURLSessionTask, didCompleteWithError: NSError?) {
        val events = lock.withLock { sockets.remove(task.taskIdentifier) } ?: return
        val status = (task.response as? NSHTTPURLResponse)?.statusCode
        val code = (task as? NSURLSessionWebSocketTask)?.closeCode ?: 0L
        events.closed(
            when {
                status != null && status != SWITCHING.toLong() -> SocketEnd("HTTP $status", refused = status)
                didCompleteWithError != null -> SocketEnd("${didCompleteWithError.domain} ${didCompleteWithError.code}", error = transportError(didCompleteWithError))
                else -> SocketEnd("closed $code")
            },
        )
    }
}

// --- shared by the iOS ports ----------------------------------------------------------------------

internal inline fun <T> NSLock.withLock(work: () -> T): T {
    lock()
    try {
        return work()
    } finally {
        unlock()
    }
}

internal fun ByteArray.toNSData(): NSData =
    if (isEmpty()) NSData() else usePinned { NSData.dataWithBytes(it.addressOf(0), size.convert()) }

internal fun NSData.toByteArray(): ByteArray = bytes?.readBytes(length.toInt()) ?: ByteArray(0)
