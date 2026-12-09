package vitapmate.data

import android.webkit.CookieManager
import java.io.File
import java.net.HttpCookie
import java.net.URI
import java.util.Base64
import vitapmate.core.CookiePort
import vitapmate.observability.Log

/**
 * Lightweight RFC-6265 cookie jar for VTOP (`Host.cookies`), persisted in private app storage
 * without initializing Android's Chromium WebView ([CookieManager]). Loading `CookieManager` pulls
 * 25–45 MB of Chromium native libraries and threads into the process; instead, cookies stay here
 * for all Rust VTOP hops and are synchronized to/from [CookieManager] lazily only when the in-app
 * VTOP WebView opens ([syncToWebView] / [syncFromWebView]). Values are never logged.
 */
object VtopCookies : CookiePort {
    private const val FILE_NAME = "vtop_cookies.v1"

    internal class Jar(
        private var storeFile: File? = null,
        private val nowMs: () -> Long = System::currentTimeMillis,
    ) {
        private data class Key(val domain: String, val path: String, val name: String)
        internal data class Entry(
            val domain: String,
            val path: String,
            val name: String,
            val value: String,
            val hostOnly: Boolean,
            val secure: Boolean,
            val httpOnly: Boolean,
            val expiresAtMs: Long, // -1L = session cookie
        ) {
            fun expired(now: Long): Boolean = expiresAtMs >= 0L && now >= expiresAtMs

            fun matches(host: String, reqPath: String, isHttps: Boolean): Boolean {
                if (secure && !isHttps) return false
                val hostOk = if (hostOnly) host == domain else (host == domain || host.endsWith(".$domain"))
                if (!hostOk) return false
                return reqPath == path || (reqPath.startsWith(path) && (path.endsWith("/") || reqPath.getOrNull(path.length) == '/'))
            }

            fun toSetCookieHeader(): String = buildString {
                append(name).append('=').append(value)
                append("; Path=").append(path)
                if (!hostOnly) append("; Domain=").append(domain)
                if (secure) append("; Secure")
                if (httpOnly) append("; HttpOnly")
            }
        }

        private val lock = Any()
        private val entries = LinkedHashMap<Key, Entry>()
        private var loaded = false

        fun init(dir: File) = synchronized(lock) {
            storeFile = File(dir, FILE_NAME)
            loaded = false
            entries.clear()
        }

        private fun ensureLoadedLocked() {
            if (loaded) return
            loaded = true
            val file = storeFile ?: return
            if (!file.isFile) return
            val now = nowMs()
            runCatching {
                file.forEachLine { line ->
                    val entry = decode(line) ?: return@forEachLine
                    if (!entry.expired(now)) {
                        entries[Key(entry.domain, entry.path, entry.name)] = entry
                    }
                }
            }.onFailure { e -> Log.warn("cookies", "load failed: ${e::class.simpleName}") }
        }

        fun cookie(url: String): String? = synchronized(lock) {
            ensureLoadedLocked()
            val uri = parseUri(url) ?: return null
            val host = uri.host?.lowercase() ?: return null
            val path = uri.rawPath.orEmpty().ifEmpty { "/" }
            val isHttps = uri.scheme.equals("https", ignoreCase = true)
            val now = nowMs()
            val matched = mutableListOf<Entry>()
            val iter = entries.values.iterator()
            while (iter.hasNext()) {
                val entry = iter.next()
                if (entry.expired(now)) {
                    iter.remove()
                } else if (entry.matches(host, path, isHttps)) {
                    matched.add(entry)
                }
            }
            if (matched.isEmpty()) return null
            // RFC 6265 §5.4: longer paths first.
            matched.sortByDescending { it.path.length }
            matched.joinToString("; ") { "${it.name}=${it.value}" }
        }

        fun setCookies(url: String, headers: List<String>) {
            synchronized(lock) {
                ensureLoadedLocked()
                val uri = parseUri(url) ?: return
                val reqHost = uri.host?.lowercase() ?: return
                val defaultPath = defaultPathOf(uri.rawPath)
                val now = nowMs()
                for (header in headers) {
                    val parsed = runCatching { HttpCookie.parse(header) }.getOrNull() ?: continue
                    for (c in parsed) {
                        val name = c.name?.trim().orEmpty()
                        if (name.isEmpty()) continue
                        val rawDomain = c.domain?.trim().orEmpty()
                        val hostOnly = rawDomain.isEmpty()
                        val domain = if (hostOnly) reqHost else rawDomain.trimStart('.').lowercase()
                        if (!hostOnly && reqHost != domain && !reqHost.endsWith(".$domain")) continue
                        val path = c.path?.takeIf { it.startsWith("/") } ?: defaultPath
                        val key = Key(domain, path, name)
                        val maxAge = c.maxAge
                        if (maxAge == 0L || c.hasExpired()) {
                            entries.remove(key)
                        } else {
                            val expiresAt = if (maxAge > 0L) now + maxAge * 1000L else -1L
                            entries[key] = Entry(
                                domain = domain,
                                path = path,
                                name = name,
                                value = c.value.orEmpty(),
                                hostOnly = hostOnly,
                                secure = c.secure,
                                httpOnly = c.isHttpOnly,
                                expiresAtMs = expiresAt,
                            )
                        }
                    }
                }
            }
        }

        /** Absorbs plain `"k1=v1; k2=v2"` cookies read back from [CookieManager.getCookie]. */
        fun mergeCookieHeader(url: String, header: String): Boolean = synchronized(lock) {
            ensureLoadedLocked()
            val uri = parseUri(url) ?: return false
            val host = uri.host?.lowercase() ?: return false
            val isHttps = uri.scheme.equals("https", ignoreCase = true)
            var changed = false
            for (part in header.split(';')) {
                val eq = part.indexOf('=')
                if (eq <= 0) continue
                val name = part.substring(0, eq).trim()
                val value = part.substring(eq + 1).trim()
                if (name.isEmpty()) continue
                val existing = entries.values.firstOrNull {
                    it.name == name && (if (it.hostOnly) host == it.domain else (host == it.domain || host.endsWith(".${it.domain}")))
                }
                if (existing != null) {
                    if (existing.value != value) {
                        entries[Key(existing.domain, existing.path, existing.name)] = existing.copy(value = value)
                        changed = true
                    }
                } else {
                    val key = Key(host, "/", name)
                    entries[key] = Entry(host, "/", name, value, hostOnly = true, secure = isHttps, httpOnly = false, expiresAtMs = -1L)
                    changed = true
                }
            }
            changed
        }

        fun snapshot(): List<Entry> = synchronized(lock) {
            ensureLoadedLocked()
            val now = nowMs()
            entries.values.removeAll { it.expired(now) }
            entries.values.toList()
        }

        fun clear() {
            synchronized(lock) {
                loaded = true
                entries.clear()
                storeFile?.let { f -> runCatching { f.delete() } }
            }
        }

        fun flush() {
            synchronized(lock) {
                ensureLoadedLocked()
                val file = storeFile ?: return
                val now = nowMs()
                entries.values.removeAll { it.expired(now) }
                if (entries.isEmpty()) {
                    runCatching { file.delete() }
                    return
                }
                runCatching {
                    file.parentFile?.mkdirs()
                    val tmp = File(file.parentFile, "${file.name}.tmp")
                    tmp.bufferedWriter().use { out ->
                        for (entry in entries.values) {
                            out.write(encode(entry))
                            out.newLine()
                        }
                    }
                    if (!tmp.renameTo(file)) {
                        tmp.copyTo(file, overwrite = true)
                        tmp.delete()
                    }
                }.onFailure { e -> Log.warn("cookies", "flush failed: ${e::class.simpleName}") }
            }
        }

        private fun parseUri(url: String): URI? = runCatching { URI(url) }.getOrNull()

        private fun defaultPathOf(rawPath: String?): String {
            if (rawPath.isNullOrEmpty() || !rawPath.startsWith("/")) return "/"
            val slash = rawPath.lastIndexOf('/')
            return if (slash <= 0) "/" else rawPath.substring(0, slash)
        }

        private fun encode(e: Entry): String {
            val enc = Base64.getEncoder()
            fun b64(s: String) = enc.encodeToString(s.toByteArray(Charsets.UTF_8))
            return listOf(
                b64(e.domain),
                b64(e.path),
                b64(e.name),
                b64(e.value),
                if (e.hostOnly) "1" else "0",
                if (e.secure) "1" else "0",
                if (e.httpOnly) "1" else "0",
                e.expiresAtMs.toString(),
            ).joinToString("\t")
        }

        private fun decode(line: String): Entry? {
            val parts = line.split('\t')
            if (parts.size != 8) return null
            val dec = Base64.getDecoder()
            fun unb64(s: String) = String(dec.decode(s), Charsets.UTF_8)
            return runCatching {
                Entry(
                    domain = unb64(parts[0]),
                    path = unb64(parts[1]),
                    name = unb64(parts[2]),
                    value = unb64(parts[3]),
                    hostOnly = parts[4] == "1",
                    secure = parts[5] == "1",
                    httpOnly = parts[6] == "1",
                    expiresAtMs = parts[7].toLong(),
                )
            }.getOrNull()
        }
    }

    private val jar = Jar()
    @Volatile private var webViewAttached = false

    fun init(filesDir: File) {
        jar.init(filesDir)
    }

    override fun cookie(url: String): String? = guard("read", null) { jar.cookie(url) }

    override fun setCookies(url: String, cookies: List<String>) = guard("store", Unit) {
        jar.setCookies(url, cookies)
        if (webViewAttached) {
            runCatching {
                val cm = CookieManager.getInstance()
                cookies.forEach { cm.setCookie(url, it) }
            }
        }
    }

    override fun clear() = guard("clear", Unit) {
        jar.clear()
        if (webViewAttached) {
            clearWebViewJar()
        }
    }

    override fun flush() = guard("flush", Unit) {
        jar.flush()
        if (webViewAttached) {
            runCatching { CookieManager.getInstance().flush() }
        }
    }

    /**
     * Seeds Android's WebView [CookieManager] with the current VTOP cookies right before opening
     * the in-app VTOP browser, clearing any stale WebView cookies first. Never called until WebView
     * is actually opened.
     */
    fun syncToWebView(originUrl: String) = guard("sync_to_webview", Unit) {
        webViewAttached = true
        val cm = CookieManager.getInstance()
        @Suppress("DEPRECATION") // Synchronous removal prevents a race with setCookie immediately below.
        cm.removeAllCookie()
        val scheme = runCatching { URI(originUrl).scheme }.getOrNull() ?: "https"
        for (entry in jar.snapshot()) {
            val target = "$scheme://${entry.domain}${entry.path}"
            cm.setCookie(target, entry.toSetCookieHeader())
        }
        cm.flush()
    }

    /** Absorbs any cookie updates made inside the VTOP WebView back into the lightweight jar. */
    fun syncFromWebView(url: String) = guard("sync_from_webview", Unit) {
        if (!webViewAttached) return@guard
        val header = CookieManager.getInstance().getCookie(url) ?: return@guard
        if (jar.mergeCookieHeader(url, header)) {
            jar.flush()
        }
    }

    @Suppress("DEPRECATION")
    private fun clearWebViewJar() {
        runCatching {
            CookieManager.getInstance().apply {
                removeAllCookie()
                flush()
            }
        }.onFailure { e -> Log.warn("cookies", "webview clear failed: ${e::class.simpleName}") }
    }

    private inline fun <T> guard(what: String, fallback: T, work: () -> T): T = runCatching(work).getOrElse { e ->
        Log.warn("cookies", "$what failed: ${e::class.simpleName}")
        fallback
    }
}
