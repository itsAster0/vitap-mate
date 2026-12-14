@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.host

import kotlin.coroutines.cancellation.CancellationException
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.js.ExperimentalWasmJsInterop
import kotlin.js.JsAny
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.Core
import vitapmate.core.Header
import vitapmate.core.HttpRequest
import vitapmate.core.HttpResponse
import vitapmate.core.NetPort
import vitapmate.core.ProofFrame
import vitapmate.core.ProofOpened
import vitapmate.core.TransportError
import vitapmate.platform.writeFileBytes

private const val MAX_IN_MEMORY_BODY_BYTES = 16 shl 20
private const val DEFAULT_TIMEOUT_MS = 30_000
private const val MAX_PENDING_WS_EVENTS = 1024
private const val PROOF_INBOX_CAPACITY = 256
private const val WS_OPEN_STATE = 1
private const val CLOSE_NORMAL = 1000
private const val VTOP_ORIGIN = "https://vtop.vitap.ac.in"

internal interface WsSink {
    fun onOpen(id: ULong)
    fun onText(id: ULong, text: String)
    fun onClosed(id: ULong, reason: String)
}

/**
 * Browser [NetPort] over `fetch()` and `WebSocket`:
 * - Proxied VTOP hops (matching [proxyOrigin]) use the proxy's browser encapsulation protocol
 *   (`X-Vmate-Encap: 1`, translating forbidden request headers to `X-Vmate-*` and unwrapping
 *   `X-Vmate-Status`, `X-Vmate-Location`, and `X-Vmate-Set-Cookie`).
 * - Non-proxy requests (Convex `/v1/...`, `/guides/...`, etc.) use standard `fetch()` with
 *   `AbortController` timeouts.
 * - Convex `/api/sync` and proof `/proof/v2?ticket=` sockets use browser `WebSocket`.
 *
 * Logs nothing: Rust logs each request without secrets.
 */
class WebNetPort(proxyOrigin: String) : NetPort {
    internal val proxyOrigin: String = proxyOrigin.trimEnd('/')
    private val proxyBaseOrigin: String = originOf(this.proxyOrigin)

    private var wsSink: WsSink? = null
    private var drainingWs = false
    private val pendingWsEvents = ArrayDeque<WsEvent>()
    private val convexSockets = LinkedHashMap<ULong, JsAny>()

    private var lastProofId = 0uL
    private val proofSockets = LinkedHashMap<ULong, ProofSocket>()

    /** Delivers Convex WebSocket events to [core], flushing any events buffered before attach. */
    fun attach(core: Core) = attach(
        object : WsSink {
            override fun onOpen(id: ULong) = core.wsOnOpen(id)
            override fun onText(id: ULong, text: String) = core.wsOnText(id, text)
            override fun onClosed(id: ULong, reason: String) = core.wsOnClosed(id, reason)
        },
    )

    internal fun attach(sink: WsSink) {
        wsSink = sink
        if (!drainingWs && pendingWsEvents.isNotEmpty()) {
            drainPendingWs(sink)
        }
    }

    internal fun isProxiedVtop(url: String): Boolean =
        proxyOrigin.isNotEmpty() &&
            (url == proxyOrigin || url.startsWith("$proxyOrigin/") || url.startsWith("$proxyOrigin?"))

    /** Rewrites a direct VTOP URL through [proxyOrigin] when configured. */
    internal fun proxiedUrl(url: String): String =
        if (proxyOrigin.isNotEmpty() && url.startsWith("$VTOP_ORIGIN/")) {
            proxyOrigin + url.removePrefix(VTOP_ORIGIN)
        } else {
            url
        }

    override suspend fun httpSend(request: HttpRequest): HttpResponse {
        val scheme = request.url.substringBefore(':', missingDelimiterValue = "").lowercase()
        if (scheme != "http" && scheme != "https") {
            throw TransportError.Other("bad URL")
        }

        val encap = isProxiedVtop(request.url)
        val jsHeaders = buildRequestHeaders(request.headers, encap)
        val hasBody = !request.method.equals("GET", ignoreCase = true) &&
            !request.method.equals("HEAD", ignoreCase = true) &&
            request.body.isNotEmpty()
        val jsBody = if (hasBody) request.body.toJsUint8Array() else null

        val controller = jsNewAbortController()
        var timedOut = false
        val timeoutMs = if (request.timeoutMs == 0u) DEFAULT_TIMEOUT_MS else request.timeoutMs.toInt()
        val timerId = jsSetTimeout(timeoutMs) {
            timedOut = true
            jsAbort(controller)
        }

        return try {
            val response = awaitAbortable(
                jsFetch(request.url, request.method, jsHeaders, jsBody, controller),
                controller,
            ) ?: throw TransportError.Other("no response")

            val (status, outHeaders) = unwrapResponseHeaders(response)
            val emptyBody = request.method.equals("HEAD", ignoreCase = true) ||
                status == 204u.toUShort() ||
                status == 304u.toUShort()
            val bytes = if (emptyBody) {
                ByteArray(0)
            } else {
                val buf = awaitAbortable(jsResponseArrayBuffer(response), controller)
                if (buf == null) ByteArray(0) else jsArrayBufferToByteArray(buf)
            }

            if (request.downloadTo == null && bytes.size > MAX_IN_MEMORY_BODY_BYTES) {
                throw TransportError.Other("response body exceeds $MAX_IN_MEMORY_BODY_BYTES bytes")
            }

            val dest = request.downloadTo
            if (dest != null) {
                writeFileBytes(dest, bytes)
                HttpResponse(status, outHeaders, request.url, ByteArray(0), bytes.size.toULong())
            } else {
                HttpResponse(status, outHeaders, request.url, bytes, null)
            }
        } catch (e: TransportError) {
            throw e
        } catch (e: CancellationException) {
            if (timedOut) {
                throw TransportError.Timeout("timed out after $timeoutMs ms")
            }
            throw e
        } catch (e: JsBridgeException) {
            throw mapFetchError(e, timedOut, timeoutMs)
        } catch (e: Throwable) {
            if (timedOut) {
                throw TransportError.Timeout("timed out after $timeoutMs ms")
            }
            throw TransportError.Other(e::class.simpleName ?: "fetch failed")
        } finally {
            jsClearTimeout(timerId)
        }
    }

    private fun buildRequestHeaders(headers: List<Header>, encap: Boolean): JsAny {
        val out = jsNewHeaders()
        if (encap) {
            jsHeadersAppend(out, "X-Vmate-Encap", "1")
        }
        for (header in headers) {
            val lower = header.name.lowercase()
            if (lower == "host" || lower == "content-length") continue
            val mappedName = if (encap) {
                when (lower) {
                    "cookie" -> "X-Vmate-Cookie"
                    "referer" -> "X-Vmate-Referer"
                    "origin" -> "X-Vmate-Origin"
                    "user-agent" -> "X-Vmate-User-Agent"
                    else -> header.name
                }
            } else {
                header.name
            }
            runCatching { jsHeadersAppend(out, mappedName, header.value) }
        }
        return out
    }

    private fun unwrapResponseHeaders(response: JsAny): Pair<UShort, List<Header>> {
        val encapStatus = jsResponseHeader(response, "x-vmate-status")
            ?.trim()
            ?.toIntOrNull()
            ?.takeIf { it in 100..599 }
        val rawPairs = jsResponseHeaderPairs(response)
        val count = jsArrayLength(rawPairs)
        val rawHeaders = ArrayList<Header>(count)
        for (i in 0 until count) {
            val pair = jsArrayGet(rawPairs, i) ?: continue
            rawHeaders.add(Header(jsPairFirst(pair), jsPairSecond(pair)))
        }

        if (encapStatus != null) {
            val out = ArrayList<Header>(rawHeaders.size + 4)
            var encapLocation: String? = null
            var encapCookiesJson: String? = null
            for (header in rawHeaders) {
                when (header.name.lowercase()) {
                    "x-vmate-status", "content-encoding", "content-length" -> Unit
                    "x-vmate-location" -> encapLocation = header.value
                    "x-vmate-set-cookie" -> encapCookiesJson = header.value
                    else -> out.add(header)
                }
            }
            encapLocation?.let { loc ->
                out.add(Header("location", normalizeEncapLocation(loc)))
            }
            encapCookiesJson?.let { rawJson ->
                for (cookie in parseJsonStringArray(rawJson)) {
                    out.add(Header("set-cookie", cookie))
                }
            }
            return encapStatus.toUShort() to out
        }

        val inflated = rawHeaders.any { it.name.equals("content-encoding", ignoreCase = true) }
        val filtered = if (inflated) {
            rawHeaders.filterNot {
                val lower = it.name.lowercase()
                lower == "content-encoding" || lower == "content-length"
            }
        } else {
            rawHeaders
        }
        return jsResponseStatus(response).toUShort() to filtered
    }

    /**
     * When [proxyOrigin] has a path prefix (e.g. `https://host/_vtop`), the proxy Worker writes
     * `X-Vmate-Location` against `url.origin` (`https://host/vtop/...`). Re-attach the prefix so
     * Rust's `reorigin(loc, proxy, DEFAULT_BASE_URL)` maps it cleanly back to VTOP.
     */
    private fun normalizeEncapLocation(location: String): String {
        if (proxyBaseOrigin.isEmpty() || proxyOrigin == proxyBaseOrigin) return location
        if (location.startsWith("$proxyBaseOrigin/") && !location.startsWith("$proxyOrigin/")) {
            return proxyOrigin + location.removePrefix(proxyBaseOrigin)
        }
        return location
    }

    private fun parseJsonStringArray(raw: String): List<String> {
        val parsed = runCatching { jsParseJsonStringArray(raw) }.getOrNull() ?: return emptyList()
        val count = jsArrayLength(parsed)
        val out = ArrayList<String>(count)
        for (i in 0 until count) {
            val item = jsStringArrayGet(parsed, i)
            if (item != null) out.add(item)
        }
        return out
    }

    private fun mapFetchError(err: JsBridgeException, timedOut: Boolean, timeoutMs: Int): TransportError = when {
        timedOut || err.jsName == "AbortError" || err.jsName == "TimeoutError" ->
            TransportError.Timeout("timed out after $timeoutMs ms")
        err.jsName == "TypeError" ->
            TransportError.Connect(err.message.ifEmpty { "network error" })
        else ->
            TransportError.Other(err.message.ifEmpty { err.jsName })
    }

    // --- Convex WebSocket -------------------------------------------------------------------------

    override fun wsOpen(id: ULong, url: String) {
        if (!isWsUrl(url)) {
            emitWs(WsEvent.Closed(id, "bad URL"))
            return
        }
        var hadError = false
        var closed = false
        var socketRef: JsAny? = null
        val ws = try {
            jsOpenWebSocket(
                url = url,
                binaryArrayBuffer = false,
                onOpen = { emitWs(WsEvent.Open(id)) },
                onText = { text -> emitWs(WsEvent.Text(id, text)) },
                onBinary = { _ -> Unit },
                onError = { hadError = true },
                onClose = { code, reason ->
                    if (!closed) {
                        closed = true
                        if (convexSockets[id] === socketRef) convexSockets.remove(id)
                        val detail = when {
                            reason.isNotEmpty() -> reason
                            hadError -> "error $code"
                            else -> "closed $code"
                        }
                        emitWs(WsEvent.Closed(id, detail))
                    }
                },
            )
        } catch (e: Throwable) {
            emitWs(WsEvent.Closed(id, e::class.simpleName ?: "open failed"))
            return
        }
        socketRef = ws
        convexSockets[id] = ws
    }

    override fun wsSend(id: ULong, text: String): Boolean {
        val ws = convexSockets[id] ?: return false
        if (jsWsReadyState(ws) != WS_OPEN_STATE) return false
        return runCatching { jsWsSendText(ws, text) }.isSuccess
    }

    override fun wsDisconnect(id: ULong) {
        val ws = convexSockets.remove(id) ?: return
        runCatching { jsWsClose(ws, CLOSE_NORMAL) }
    }

    private fun emitWs(event: WsEvent) {
        val sink = wsSink
        if (sink == null || drainingWs) {
            enqueuePendingWs(event)
            return
        }
        if (pendingWsEvents.isNotEmpty()) {
            enqueuePendingWs(event)
            drainPendingWs(sink)
            return
        }
        deliverWs(sink, event)
    }

    private fun enqueuePendingWs(event: WsEvent) {
        if (pendingWsEvents.size >= MAX_PENDING_WS_EVENTS) {
            pendingWsEvents.removeFirst()
            if (event !is WsEvent.Closed) {
                wsDisconnect(event.id)
            }
        }
        pendingWsEvents.addLast(event)
    }

    private fun drainPendingWs(sink: WsSink) {
        drainingWs = true
        try {
            while (pendingWsEvents.isNotEmpty()) {
                deliverWs(sink, pendingWsEvents.removeFirst())
            }
        } finally {
            drainingWs = false
        }
    }

    private fun deliverWs(sink: WsSink, event: WsEvent) {
        runCatching {
            when (event) {
                is WsEvent.Open -> sink.onOpen(event.id)
                is WsEvent.Text -> sink.onText(event.id, event.text)
                is WsEvent.Closed -> sink.onClosed(event.id, event.reason)
            }
        }
    }

    // --- Account-proof WebSocket ------------------------------------------------------------------

    override suspend fun proofWsOpen(url: String, headers: List<Header>, timeoutMs: UInt): ProofOpened {
        // Browser WebSocket cannot attach custom HTTP headers; /proof/v2 carries its ticket in query params.
        if (!isWsUrl(url)) throw TransportError.Other("bad URL")
        val id = ++lastProofId
        val inbox = Channel<ProofFrame>(PROOF_INBOX_CAPACITY)
        val upgrade = CompletableDeferred<ProofOpened>()
        var socketRef: JsAny? = null
        var hadError = false

        val ws = try {
            jsOpenWebSocket(
                url = url,
                binaryArrayBuffer = true,
                onOpen = { upgrade.complete(ProofOpened.Open(id)) },
                onText = { text ->
                    if (!inbox.trySend(ProofFrame.Text(text)).isSuccess) {
                        socketRef?.let { runCatching { jsWsClose(it, CLOSE_NORMAL) } }
                    }
                },
                onBinary = { buf ->
                    val frame = ProofFrame.Binary(jsArrayBufferToByteArray(buf))
                    if (!inbox.trySend(frame).isSuccess) {
                        socketRef?.let { runCatching { jsWsClose(it, CLOSE_NORMAL) } }
                    }
                },
                onError = { hadError = true },
                onClose = { code, reason ->
                    inbox.close()
                    if (!upgrade.isCompleted) {
                        val detail = when {
                            reason.isNotEmpty() -> reason
                            hadError -> "connect error $code"
                            else -> "closed $code"
                        }
                        upgrade.completeExceptionally(TransportError.Connect(detail))
                    }
                },
            )
        } catch (e: Throwable) {
            inbox.close()
            throw TransportError.Connect(e::class.simpleName ?: "open failed")
        }
        socketRef = ws
        proofSockets[id] = ProofSocket(ws, inbox)

        var answer: ProofOpened? = null
        try {
            answer = if (timeoutMs == 0u) {
                upgrade.await()
            } else {
                withTimeoutOrNull(timeoutMs.toLong()) { upgrade.await() }
                    ?: throw TransportError.Timeout("upgrade")
            }
            return answer
        } finally {
            if (answer !is ProofOpened.Open) {
                proofWsShutdown(id)
            }
        }
    }

    override suspend fun proofWsSend(id: ULong, frame: ProofFrame) {
        val state = proofSockets[id] ?: throw TransportError.Other("closed")
        if (jsWsReadyState(state.ws) != WS_OPEN_STATE) throw TransportError.Other("closed")
        val ok = runCatching {
            when (frame) {
                is ProofFrame.Binary -> jsWsSendBinary(state.ws, frame.data.toJsUint8Array())
                is ProofFrame.Text -> jsWsSendText(state.ws, frame.text)
            }
        }.isSuccess
        if (!ok) throw TransportError.Other("closed")
    }

    override suspend fun proofWsReceive(id: ULong): ProofFrame? {
        val state = proofSockets[id] ?: return null
        val frame = state.inbox.receiveCatching().getOrNull()
        if (frame == null && proofSockets[id] === state) {
            proofSockets.remove(id)
        }
        return frame
    }

    override fun proofWsShutdown(id: ULong) {
        val closing = proofSockets.remove(id) ?: return
        runCatching { jsWsClose(closing.ws, CLOSE_NORMAL) }
        closing.inbox.close()
    }

    private class ProofSocket(val ws: JsAny, val inbox: Channel<ProofFrame>)

    private sealed interface WsEvent {
        val id: ULong
        class Open(override val id: ULong) : WsEvent
        class Text(override val id: ULong, val text: String) : WsEvent
        class Closed(override val id: ULong, val reason: String) : WsEvent
    }
}

private suspend fun awaitAbortable(promise: JsAny, controller: JsAny): JsAny? =
    suspendCancellableCoroutine { cont ->
        cont.invokeOnCancellation { runCatching { jsAbort(controller) } }
        jsPromiseThen(
            promise,
            onResolve = { value -> if (cont.isActive) cont.resume(value) },
            onReject = { err ->
                if (cont.isActive) {
                    cont.resumeWithException(JsBridgeException(jsErrorName(err), jsErrorMessage(err)))
                }
            },
        )
    }

private fun isWsUrl(url: String): Boolean {
    val scheme = url.substringBefore(':', missingDelimiterValue = "").lowercase()
    return scheme == "ws" || scheme == "wss"
}

private fun originOf(url: String): String {
    val idx = url.indexOf("://")
    if (idx < 0) return ""
    val slash = url.indexOf('/', idx + 3)
    return if (slash < 0) url else url.substring(0, slash)
}

private fun jsNewAbortController(): JsAny = js("new AbortController()")

@Suppress("UnusedParameter")
private fun jsAbort(controller: JsAny): Unit = js("{ controller.abort(); }")

@Suppress("UnusedParameter")
private fun jsSetTimeout(ms: Int, block: () -> Unit): Int = js("setTimeout(block, ms) | 0")

@Suppress("UnusedParameter")
private fun jsClearTimeout(id: Int): Unit = js("{ clearTimeout(id); }")

private fun jsNewHeaders(): JsAny = js("new Headers()")

@Suppress("UnusedParameter")
private fun jsHeadersAppend(headers: JsAny, name: String, value: String): Unit =
    js("{ headers.append(name, value); }")

@Suppress("UnusedParameter")
private fun jsFetch(
    url: String,
    method: String,
    headers: JsAny,
    body: JsAny?,
    controller: JsAny,
): JsAny = js(
    """
    fetch(url, {
      method,
      headers,
      body: body ?? undefined,
      credentials: 'omit',
      redirect: 'manual',
      signal: controller.signal,
    })
    """,
)

@Suppress("UnusedParameter")
private fun jsResponseStatus(response: JsAny): Int = js("response.status | 0")

@Suppress("UnusedParameter")
private fun jsResponseHeader(response: JsAny, name: String): String? = js("response.headers.get(name)")

@Suppress("UnusedParameter")
private fun jsResponseHeaderPairs(response: JsAny): JsAny = js(
    """
    (() => {
      const pairs = [];
      response.headers.forEach((value, name) => pairs.push([name, value]));
      return pairs;
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsResponseArrayBuffer(response: JsAny): JsAny = js("response.arrayBuffer()")

@Suppress("UnusedParameter")
private fun jsPairFirst(pair: JsAny): String = js("pair[0]")

@Suppress("UnusedParameter")
private fun jsPairSecond(pair: JsAny): String = js("pair[1]")

@Suppress("UnusedParameter")
private fun jsParseJsonStringArray(raw: String): JsAny? = js(
    """
    (() => {
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed.filter(v => typeof v === 'string') : null;
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsStringArrayGet(arr: JsAny, index: Int): String? = js("arr[index] ?? null")

@Suppress("UnusedParameter")
private fun jsOpenWebSocket(
    url: String,
    binaryArrayBuffer: Boolean,
    onOpen: () -> Unit,
    onText: (String) -> Unit,
    onBinary: (JsAny) -> Unit,
    onError: () -> Unit,
    onClose: (Int, String) -> Unit,
): JsAny = js(
    """
    (() => {
      const ws = new WebSocket(url);
      if (binaryArrayBuffer) ws.binaryType = 'arraybuffer';
      ws.onopen = () => onOpen();
      ws.onmessage = (e) => {
        if (typeof e.data === 'string') {
          onText(e.data);
        } else if (e.data instanceof ArrayBuffer) {
          onBinary(e.data);
        } else if (e.data && typeof e.data.arrayBuffer === 'function') {
          e.data.arrayBuffer().then(buf => onBinary(buf));
        }
      };
      ws.onerror = () => onError();
      ws.onclose = (e) => onClose((e && e.code) | 0, (e && typeof e.reason === 'string') ? e.reason : '');
      return ws;
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsWsReadyState(ws: JsAny): Int = js("ws.readyState | 0")

@Suppress("UnusedParameter")
private fun jsWsSendText(ws: JsAny, text: String): Unit = js("{ ws.send(text); }")

@Suppress("UnusedParameter")
private fun jsWsSendBinary(ws: JsAny, bytes: JsAny): Unit = js("{ ws.send(bytes); }")

@Suppress("UnusedParameter")
private fun jsWsClose(ws: JsAny, code: Int): Unit = js("{ ws.close(code); }")
