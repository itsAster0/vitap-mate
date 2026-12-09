@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.host

import kotlinx.cinterop.ExperimentalForeignApi
import platform.Foundation.NSApplicationSupportDirectory
import platform.Foundation.NSData
import platform.Foundation.NSDate
import platform.Foundation.NSFileManager
import platform.Foundation.NSHTTPCookie
import platform.Foundation.NSHTTPCookieStorage
import platform.Foundation.NSJSONSerialization
import platform.Foundation.NSLock
import platform.Foundation.NSPropertyListBinaryFormat_v1_0
import platform.Foundation.NSPropertyListSerialization
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSURL
import platform.Foundation.NSURLIsExcludedFromBackupKey
import platform.Foundation.NSUserDomainMask
import platform.Foundation.dataWithContentsOfFile
import platform.Foundation.distantPast
import platform.Foundation.timeIntervalSince1970
import platform.Foundation.writeToFile
import platform.WebKit.WKWebsiteDataStore
import platform.WebKit.WKWebsiteDataTypeCookies
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_main_queue
import vitapmate.core.CookiePort
import vitapmate.observability.Log

private const val FILE_NAME = "vtop_cookies.v1"

/**
 * VTOP's cookies in [NSHTTPCookieStorage.sharedHTTPCookieStorage], which matches, replaces and
 * expires them. It forgets session cookies when the app ends (VTOP's are), so [flush] keeps those
 * in a file. Changes are copied to the web view's store, which lives in another process: a web view
 * that shows VTOP calls [syncToWebView] before it loads and [syncFromWebView] after. Values are
 * never logged.
 */
object IosCookiePort : CookiePort {
    private val storage get() = NSHTTPCookieStorage.sharedHTTPCookieStorage
    private val webStore get() = WKWebsiteDataStore.defaultDataStore()
    private val lock = NSLock()
    internal var restored = false

    /** Bumped by [clear], so a web view read that was under way can't bring the cookies back. */
    private var generation = 0

    /** Runs [work] alone, with the last launch's session cookies back in [storage]. */
    private inline fun <T> locked(work: () -> T): T = lock.withLock {
        if (!restored) {
            restored = true
            restore()
        }
        work()
    }

    override fun cookie(url: String): String? = locked {
        val cookies = NSURL.URLWithString(url)?.let(storage::cookiesForURL).orEmpty()
        NSHTTPCookie.requestHeaderFieldsWithCookies(cookies)["Cookie"] as? String
    }?.ifEmpty { null }

    override fun setCookies(url: String, cookies: List<String>) {
        val origin = NSURL.URLWithString(url) ?: return
        val parsed = cookies.flatMap { NSHTTPCookie.cookiesWithResponseHeaderFields(mapOf<Any?, Any?>("Set-Cookie" to it), origin) }
        locked {
            storage.setCookies(parsed, forURL = origin, mainDocumentURL = null)
            web { done -> setInWebStore(parsed.map { it as NSHTTPCookie }, done) }
        }
    }

    override fun clear() = locked {
        generation++
        all().forEach(storage::deleteCookie)
        NSFileManager.defaultManager.removeItemAtPath(supportFile(FILE_NAME), null)
        web(::clearWebStore)
    }

    override fun flush() = locked { save() }

    /** Makes the web view's cookies exactly these, then calls [then] on the main thread. */
    fun syncToWebView(then: () -> Unit) {
        web(::clearWebStore)
        web { done -> setInWebStore(locked { all() }, done) }
        web { done ->
            done()
            then()
        }
    }

    /** Takes back what the web view changed in the cookies for [url]. */
    fun syncFromWebView(url: String) {
        val host = NSURL.URLWithString(url)?.host?.lowercase() ?: return
        val started = locked { generation }
        web { done ->
            webStore.httpCookieStore.getAllCookies { cookies ->
                locked {
                    if (generation != started) return@locked
                    cookies.orEmpty().map { it as NSHTTPCookie }
                        .filter { ".$host".endsWith("." + it.domain.lowercase().removePrefix(".")) }
                        .forEach(storage::setCookie)
                    save()
                }
                done()
            }
        }
    }

    /** The cookies as the Cookie-Editor browser extension imports them. Secret: only for the student to copy. */
    fun exportCookieEditorJson(): String {
        // By hand: NSJSONSerialization writes a Kotlin Boolean as 1.
        fun text(value: String) = "\"" + value.replace("\\", "\\\\").replace("\"", "\\\"") + "\""
        return locked { all() }.mapIndexed { index, cookie ->
            listOfNotNull(
                "domain" to text(cookie.domain),
                "hostOnly" to !cookie.domain.startsWith("."),
                "httpOnly" to cookie.HTTPOnly,
                "name" to text(cookie.name),
                "path" to text(cookie.path),
                "sameSite" to text("unspecified"),
                "secure" to cookie.secure,
                "session" to cookie.sessionOnly,
                cookie.expiresDate?.let { "expirationDate" to it.timeIntervalSince1970.toLong() },
                "storeId" to text("0"),
                "value" to text(cookie.value),
                "id" to index + 1,
            ).joinToString(", ", "{", "}") { (key, value) -> "${text(key)}: $value" }
        }.joinToString(",\n", "[", "]")
    }

    private fun all(): List<NSHTTPCookie> = storage.cookies.orEmpty().map { it as NSHTTPCookie }

    private fun save() {
        val path = supportFile(FILE_NAME)
        val session = all().filter { it.sessionOnly }.mapNotNull { it.properties }
        if (session.isEmpty()) {
            NSFileManager.defaultManager.removeItemAtPath(path, null)
            return
        }
        val data = NSPropertyListSerialization.dataWithPropertyList(session, NSPropertyListBinaryFormat_v1_0, 0u, null)
        if (data?.writeToFile(path, atomically = true) != true) return Log.warn("cookies", "flush failed")
        NSURL.fileURLWithPath(path).setResourceValue(true, NSURLIsExcludedFromBackupKey, null)
    }

    private fun restore() {
        val data = NSData.dataWithContentsOfFile(supportFile(FILE_NAME)) ?: return
        val saved = NSPropertyListSerialization.propertyListWithData(data, 0u, null, null) as? List<*>
            ?: return Log.warn("cookies", "load failed")
        saved.mapNotNull { properties ->
            @Suppress("UNCHECKED_CAST")
            (properties as? Map<Any?, *>)?.let(NSHTTPCookie::cookieWithProperties)
        }.forEach(storage::setCookie)
    }

    /** Main thread only: web view changes one after another, as WebKit doesn't keep a clear and a set in order. */
    private val webWork = ArrayDeque<(done: () -> Unit) -> Unit>()

    private fun web(work: (done: () -> Unit) -> Unit) = dispatch_async(dispatch_get_main_queue()) {
        webWork.addLast(work)
        if (webWork.size == 1) runWebWork()
    }

    private fun runWebWork() {
        webWork.firstOrNull()?.invoke {
            webWork.removeFirst()
            runWebWork()
        }
    }

    private fun clearWebStore(done: () -> Unit) =
        webStore.removeDataOfTypes(setOf(WKWebsiteDataTypeCookies), NSDate.distantPast, done)

    private fun setInWebStore(cookies: List<NSHTTPCookie>, done: () -> Unit) {
        var left = cookies.size
        if (left == 0) done()
        cookies.forEach { cookie -> webStore.httpCookieStore.setCookie(cookie) { if (--left == 0) done() } }
    }
}

/** A file of the iOS ports, in Application Support. */
internal fun supportFile(name: String): String {
    val directory = NSSearchPathForDirectoriesInDomains(NSApplicationSupportDirectory, NSUserDomainMask, true).first() as String
    NSFileManager.defaultManager.createDirectoryAtPath(directory, withIntermediateDirectories = true, attributes = null, error = null)
    return "$directory/$name"
}
