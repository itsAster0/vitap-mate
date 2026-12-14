package vitapmate.features.vtop

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Button
import vitapmate.ui.EmptyView
import vitapmate.ui.LocalNav

@Composable
internal actual fun rememberVtopBrowserController(
    onLoginPage: () -> Unit,
    onAuthenticated: () -> Unit,
    onLost: (flow: String) -> Unit,
): VtopBrowserController = remember { VtopWebBrowser() }

@Composable
internal actual fun rememberVtopAssetCache(): VtopAssetCache = BrowserCache

/** The browser caches VTOP's files in VTOP's own tab, out of the app's reach. */
internal object BrowserCache : VtopAssetCache {
    override fun bytes(): Long = 0L

    override fun clear() = Unit
}

/** The browser's back button is the browser's, so the toolbar's arrow closes the screen, as on iOS. */
@Composable
internal actual fun rememberVtopBackHandler(
    enabled: Boolean,
    onStepBack: (onUnhandled: () -> Unit) -> Unit,
): () -> Unit {
    val nav = LocalNav.current
    return { if (enabled) onStepBack(nav::pop) else nav.pop() }
}

/** A card in place of the page: VTOP opens in its own tab, from a tap (see [VtopWebBrowser]). */
@Composable
internal actual fun VtopWebSurface(
    state: VtopWebState,
    controller: VtopBrowserController,
    background: Color,
    onViewAttached: (generation: Int) -> Unit,
    modifier: Modifier,
) {
    val currentOnViewAttached by rememberUpdatedState(onViewAttached)
    val generation = state.viewGeneration
    // Nothing to attach: the card is ready as soon as it is drawn.
    LaunchedEffect(generation) { currentOnViewAttached(generation) }
    Box(modifier.background(background), Alignment.Center) {
        EmptyView(
            icon = Lucide.ExternalLink,
            title = "VTOP opens in a new tab",
            message = "Your browser keeps VTOP's sign-in to VTOP's own site, so it opens in a tab of its own. Sign in there with your VTOP details.",
            action = {
                Button({ controller.home(reload = true) }, Modifier.testTag("vtop.open_tab"), prefix = Lucide.ExternalLink) {
                    Text("Open VTOP")
                }
            },
        )
    }
}
