package vitapmate.features.vtop

import androidx.compose.runtime.Stable
import vitapmate.core.WebSession

internal const val VTOP_LOG_SRC = "ui.vtop"

internal data class VtopPage(val url: String, val title: String, val section: String = "")

/**
 * Platform-neutral controller for the in-app VTOP browser (implemented by Android's `VtopBrowser`
 * via `VtopAndroid.kt`, ready for an iOS `WKWebView` implementation in `VtopIos.kt`).
 */
@Stable
internal interface VtopBrowserController {
    val progress: Int
    val pageLoading: Boolean
    val busy: Boolean
    val hasContent: Boolean
    val error: String?
    val page: VtopPage?
    val canStepBack: Boolean
    val reloading: Boolean

    var flow: String?
    var dark: Boolean
    var compact: Boolean
    var desktop: Boolean
    var onVisit: (VtopPage) -> Unit
    var onPull: (Float) -> Unit
    var onPullEnd: (Float) -> Unit

    fun open(session: WebSession)
    fun home(reload: Boolean = false)
    fun reload()
    fun back(done: (Boolean) -> Unit)
    fun pages(done: (List<VtopPage>) -> Unit)
    fun openMenu(url: String)
    fun applyPreferences()
    fun destroy()
}

/** Platform-neutral handle to the VTOP static asset cache. */
internal interface VtopAssetCache {
    fun bytes(): Long
    fun clear()
}

/** A URL for logs: its path only, never the query (VTOP puts tokens there). */
internal fun vtopUrlPath(url: String): String {
    if (url.isEmpty()) return ""
    val withoutQuery = url.substringBefore('#').substringBefore('?')
    val schemeEnd = withoutQuery.indexOf("://")
    if (schemeEnd >= 0) {
        val pathStart = withoutQuery.indexOf('/', schemeEnd + 3)
        return if (pathStart >= 0) withoutQuery.substring(pathStart) else ""
    }
    return withoutQuery
}

/** Pure-Kotlin decimal byte formatter (`0 B`, `1.5 KB`, `3.4 MB`, `1.2 GB`). */
internal fun formatBytes(bytes: Long): String {
    val b = bytes.coerceAtLeast(0L)
    if (b < 1_000L) return "$b B"
    val units = arrayOf("KB", "MB", "GB", "TB")
    var scaled = b
    var unitIdx = -1
    while (scaled >= 1_000_000L && unitIdx < units.lastIndex - 1) {
        scaled /= 1_000L
        unitIdx++
    }
    val unit = units[unitIdx + 1]
    val tenths = (scaled + 50L) / 100L
    val whole = tenths / 10L
    val frac = tenths % 10L
    return if (whole >= 100L || frac == 0L) "$whole $unit" else "$whole.$frac $unit"
}
