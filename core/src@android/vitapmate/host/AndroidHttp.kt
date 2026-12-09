package vitapmate.host

import android.content.Context
import android.net.ConnectivityManager
import android.util.Base64
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.InterruptedIOException
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.NoRouteToHostException
import java.net.Proxy
import java.net.SocketException
import java.net.URL
import java.net.UnknownHostException
import java.security.KeyStore
import java.security.cert.CertificateFactory
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLException
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.HttpResponse
import vitapmate.core.TransportError
import vitapmate.core.vtopIntermediateCa
import vitapmate.core.Header
import vitapmate.core.HttpRequest
import vitapmate.observability.Log

/** Cap on in-memory HTTP responses (when not streaming to `downloadTo`) to prevent OOM. */
internal const val MAX_IN_MEMORY_BODY_BYTES = 16 * 1024 * 1024

/** Default per-read socket timeout when Rust leaves `timeoutMs == 0u`. */
internal const val DEFAULT_READ_TIMEOUT_MS = 30_000

/**
 * Generic fallback User-Agent so neither [AndroidHttpEngine] nor [AndroidHttp] leaks
 * `packageName/versionName` or device details when a request omits `User-Agent`.
 */
internal const val DEFAULT_USER_AGENT =
    "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Mobile Safari/537.36"

internal interface HttpClient {
    suspend fun send(request: HttpRequest): HttpResponse
}

/**
 * [AndroidHttp] configured for [context]; when [inspectTraffic] is on (Developer → Inspect
 * Traffic), routes through the system Wi-Fi proxy and trusts user-installed CAs.
 */
internal fun androidHttpFor(context: Context, inspectTraffic: Boolean): AndroidHttp {
    if (!inspectTraffic) return AndroidHttp(null, emptyList())
    val proxy = context.getSystemService(ConnectivityManager::class.java)?.defaultProxy
        ?.takeIf { !it.host.isNullOrEmpty() }?.let { "${it.host}:${it.port}" }
    val cas = runCatching {
        val store = KeyStore.getInstance("AndroidCAStore").apply { load(null) }
        store.aliases().toList().filter { it.startsWith("user:") }.mapNotNull { alias ->
            store.getCertificate(alias)?.encoded?.let {
                "-----BEGIN CERTIFICATE-----\n" + Base64.encodeToString(it, Base64.DEFAULT) + "-----END CERTIFICATE-----\n"
            }
        }
    }.getOrElse { e ->
        Log.warn("core", "user CAs not read: ${e::class.simpleName}")
        emptyList()
    }
    Log.warn("core", "traffic inspection on", fields = mapOf("proxy" to (proxy ?: "none"), "cas" to "${cas.size}"))
    return AndroidHttp(proxy, cas)
}

/**
 * Single-hop HTTP over Android's [HttpURLConnection], backing [AndroidNetPort]. Rust adds and
 * stores cookies (via `CookiePort`), follows redirects, and decides retries, so this client has
 * no cookie jar and follows nothing; request bodies stream with fixed length so the platform
 * never resends them. Downloads stream directly to `downloadTo`, never whole in memory or across
 * FFI. TLS trusts system CAs plus VTOP's missing intermediate; with Developer → Inspect Traffic
 * on, also [inspectProxy] and [inspectCas]. Logs nothing: Rust logs each request without secrets.
 */
class AndroidHttp(private val inspectProxy: String?, private val inspectCas: List<String>) : HttpClient {
    private val tls by lazy {
        // VTOP drops a connection idle for 60 s; the platform's pool keeps them 5 min by default.
        System.setProperty("http.keepAliveDuration", "50000")
        val trust = trustManager(listOf(vtopIntermediateCa()) + inspectCas)
        SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), null) }.socketFactory
    }
    private val proxy by lazy { inspectProxy?.let(::httpProxy) ?: Proxy.NO_PROXY }

    override suspend fun send(request: HttpRequest): HttpResponse {
        val hop = suspend { exchange(request) }
        if (request.timeoutMs == 0u) return hop()
        return withTimeoutOrNull(request.timeoutMs.toLong()) { hop() }
            ?: throw TransportError.Timeout("timed out after ${request.timeoutMs} ms")
    }

    /**
     * One blocking exchange on the IO pool; cancelling (the hop's timeout) closes the socket. The
     * platform asks for gzip itself, so the body comes inflated and Content-Encoding / Content-Length
     * are gone from the headers.
     */
    private suspend fun exchange(request: HttpRequest): HttpResponse = suspendCancellableCoroutine { continuation ->
        val conn = URL(request.url).openConnection(proxy) as HttpURLConnection
        continuation.invokeOnCancellation {
            Dispatchers.IO.asExecutor().execute { runCatching { conn.disconnect() } }
        }
        Dispatchers.IO.asExecutor().execute {
            runCatching { blocking(conn, request) }.fold(
                onSuccess = { response ->
                    if (continuation.isActive) continuation.resume(response)
                    else request.downloadTo?.let { File(it).delete() }
                },
                onFailure = { e ->
                    if (continuation.isActive) continuation.resumeWithException(if (e is IOException) failure(e) else e)
                },
            )
        }
    }

    private fun blocking(conn: HttpURLConnection, request: HttpRequest): HttpResponse {
        (conn as? HttpsURLConnection)?.sslSocketFactory = tls
        conn.instanceFollowRedirects = false
        conn.useCaches = false
        conn.connectTimeout = request.connectTimeoutMs.toInt()
        conn.readTimeout = if (request.timeoutMs == 0u) DEFAULT_READ_TIMEOUT_MS else request.timeoutMs.coerceAtMost(Int.MAX_VALUE.toUInt()).toInt()
        conn.requestMethod = request.method
        request.headers.forEach { conn.addRequestProperty(it.name, it.value) }
        if (request.headers.none { it.name.equals("user-agent", ignoreCase = true) }) {
            conn.setRequestProperty("User-Agent", DEFAULT_USER_AGENT)
        }
        request.body.takeUnless { request.method == "GET" || request.method == "HEAD" }?.let { body ->
            conn.doOutput = true
            conn.setFixedLengthStreamingMode(body.size)
            conn.outputStream.use { it.write(body) }
        }
        val code = conn.responseCode
        val headers = conn.headerFields.flatMap { (name, values) -> if (name == null) emptyList() else values.map { Header(name, it) } }
        val stream = (if (code >= 400) conn.errorStream else conn.inputStream) ?: ByteArray(0).inputStream()
        return stream.use { input ->
            val saved = request.downloadTo?.let { path ->
                val target = File(path)
                try {
                    target.outputStream().use { input.copyTo(it) }
                } catch (e: Throwable) {
                    target.delete()
                    throw e
                }
            }
            HttpResponse(code.toUShort(), headers, request.url, if (saved == null) readBounded(input, MAX_IN_MEMORY_BODY_BYTES) else ByteArray(0), saved?.toULong())
        }
    }

    private companion object {
        fun readBounded(input: InputStream, maxBytes: Int): ByteArray {
            val out = ByteArrayOutputStream()
            val buf = ByteArray(8 * 1024)
            var total = 0
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                total += n
                if (total > maxBytes) throw IOException("response body exceeds $maxBytes bytes")
                out.write(buf, 0, n)
            }
            return out.toByteArray()
        }
        /**
         * Mirrors reqwest's `is_timeout` / `is_connect`; the platform's messages carry no URL query.
         * A SocketException (a pooled connection dropped while backgrounded: "connection abort",
         * "reset") is a connect failure so Rust retries it once unless the request is non-idempotent.
         */
        fun failure(e: IOException): TransportError {
            val reason = "${e::class.java.simpleName}: ${e.message}"
            return when (e) {
                is InterruptedIOException -> TransportError.Timeout(reason)
                is SocketException, is UnknownHostException, is NoRouteToHostException, is SSLException -> TransportError.Connect(reason)
                else -> TransportError.Other(reason)
            }
        }

        fun httpProxy(hostPort: String): Proxy? {
            val host = hostPort.substringBeforeLast(':')
            val port = hostPort.substringAfterLast(':').toIntOrNull() ?: return null
            return Proxy(Proxy.Type.HTTP, InetSocketAddress.createUnresolved(host, port))
        }

        fun trustManager(pems: List<String>): X509TrustManager {
            fun manager(store: KeyStore?) = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
                .apply { init(store) }.trustManagers.filterIsInstance<X509TrustManager>().first()
            val store = KeyStore.getInstance(KeyStore.getDefaultType()).apply { load(null) }
            manager(null).acceptedIssuers.forEachIndexed { i, ca -> store.setCertificateEntry("system$i", ca) }
            val x509 = CertificateFactory.getInstance("X.509")
            pems.flatMap { x509.generateCertificates(it.byteInputStream()) }.forEachIndexed { i, ca -> store.setCertificateEntry("extra$i", ca) }
            return manager(store)
        }
    }
}
