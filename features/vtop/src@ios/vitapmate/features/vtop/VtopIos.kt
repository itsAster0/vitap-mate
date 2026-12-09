@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.features.vtop

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.viewinterop.UIKitInteropInteractionMode
import androidx.compose.ui.viewinterop.UIKitInteropProperties
import androidx.compose.ui.viewinterop.UIKitView
import kotlinx.cinterop.ExperimentalForeignApi
import platform.Foundation.NSBundle
import platform.Foundation.NSCachesDirectory
import platform.Foundation.NSDate
import platform.Foundation.NSFileManager
import platform.Foundation.NSFileSize
import platform.Foundation.NSNumber
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSUserDomainMask
import platform.Foundation.distantPast
import platform.UIKit.UIColor
import platform.WebKit.WKWebsiteDataStore
import platform.WebKit.WKWebsiteDataTypeDiskCache
import platform.WebKit.WKWebsiteDataTypeMemoryCache
import platform.darwin.DISPATCH_TIME_NOW
import platform.darwin.NSEC_PER_SEC
import platform.darwin.dispatch_semaphore_create
import platform.darwin.dispatch_semaphore_signal
import platform.darwin.dispatch_semaphore_wait
import platform.darwin.dispatch_time
import vitapmate.platform.postMain
import vitapmate.ui.LocalNav

@Composable
internal actual fun rememberVtopBrowserController(
    onLoginPage: () -> Unit,
    onAuthenticated: () -> Unit,
    onLost: (flow: String) -> Unit,
): VtopBrowserController {
    val currentOnLoginPage by rememberUpdatedState(onLoginPage)
    val currentOnAuthenticated by rememberUpdatedState(onAuthenticated)
    val currentOnLost by rememberUpdatedState(onLost)
    return remember { VtopIosBrowser({ currentOnLoginPage() }, { currentOnAuthenticated() }, { currentOnLost(it) }) }
}

@Composable
internal actual fun rememberVtopAssetCache(): VtopAssetCache = WebKitCache

/** WebKit's own cache of the site files; unlike Android's, the app keeps no copy itself. */
internal object WebKitCache : VtopAssetCache {
    /** WebKit doesn't tell its cache's size, so this adds up its folder: in Caches, or the bundle id's folder there. */
    override fun bytes(): Long {
        val caches = NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, true).first() as String
        val files = NSFileManager.defaultManager
        return listOf("$caches/WebKit", "$caches/${NSBundle.mainBundle.bundleIdentifier}/WebKit").sumOf { folder ->
            files.subpathsAtPath(folder).orEmpty().sumOf { (files.attributesOfItemAtPath("$folder/$it", error = null)?.get(NSFileSize) as? NSNumber)?.longLongValue ?: 0L }
        }
    }

    /** Cookies and the site's storage stay. Waits for WebKit, which answers on the main thread, so never call it there. */
    override fun clear() {
        val cleared = dispatch_semaphore_create(0)
        postMain {
            WKWebsiteDataStore.defaultDataStore().removeDataOfTypes(setOf(WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache), NSDate.distantPast) {
                dispatch_semaphore_signal(cleared)
            }
        }
        dispatch_semaphore_wait(cleared, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC.toLong()))
    }
}

/** iOS has no back button, so the toolbar's arrow steps back through VTOP's pages, then closes the screen. */
@Composable
internal actual fun rememberVtopBackHandler(
    enabled: Boolean,
    onStepBack: (onUnhandled: () -> Unit) -> Unit,
): () -> Unit {
    val nav = LocalNav.current
    return { if (enabled) onStepBack(nav::pop) else nav.pop() }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal actual fun VtopWebSurface(
    state: VtopWebState,
    controller: VtopBrowserController,
    background: Color,
    onViewAttached: (generation: Int) -> Unit,
    modifier: Modifier,
) {
    val browser = controller as VtopIosBrowser
    val currentOnViewAttached by rememberUpdatedState(onViewAttached)
    val generation = state.viewGeneration
    key(generation) {
        UIKitView(
            factory = {
                browser.create(background.toUIColor()).also { web ->
                    postMain { if (browser.view == web) currentOnViewAttached(generation) }
                }
            },
            modifier = modifier,
            // The page gets every touch at once, rather than after Compose has passed on it.
            properties = UIKitInteropProperties(interactionMode = UIKitInteropInteractionMode.NonCooperative, isNativeAccessibilityEnabled = true),
        )
    }
}

private fun Color.toUIColor() = UIColor(red = red.toDouble(), green = green.toDouble(), blue = blue.toDouble(), alpha = alpha.toDouble())
