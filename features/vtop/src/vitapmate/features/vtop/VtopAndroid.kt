package vitapmate.features.vtop

import android.net.Uri
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import androidx.activity.OnBackPressedCallback
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView

@Composable
internal fun rememberVtopBrowserController(
    onLoginPage: () -> Unit,
    onAuthenticated: () -> Unit,
    onLost: (flow: String) -> Unit,
): VtopBrowserController {
    val currentOnLoginPage by rememberUpdatedState(onLoginPage)
    val currentOnAuthenticated by rememberUpdatedState(onAuthenticated)
    val currentOnLost by rememberUpdatedState(onLost)
    var fileCallback by remember { mutableStateOf<ValueCallback<Array<Uri>>?>(null) }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        fileCallback?.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result.resultCode, result.data))
        fileCallback = null
    }
    return remember {
        lateinit var browser: VtopBrowser
        browser = VtopBrowser(
            onLoginPage = { currentOnLoginPage() },
            onAuthenticated = { currentOnAuthenticated() },
            onLost = { currentOnLost(browser.flow.orEmpty()) },
            onChooseFile = { callback, params ->
                fileCallback?.onReceiveValue(null)
                fileCallback = callback
                runCatching { files.launch(params.createIntent()) }
                    .onFailure {
                        fileCallback = null
                        callback.onReceiveValue(null)
                    }
                    .isSuccess
            },
        )
        browser
    }
}

@Composable
internal fun rememberVtopAssetCache(): VtopAssetCache {
    val context = LocalContext.current
    return remember(context) {
        val assets = VtopAssets(context.cacheDir)
        object : VtopAssetCache {
            override fun bytes(): Long = assets.bytes()
            override fun clear() = assets.clear()
        }
    }
}

/**
 * Steps back through VTOP pages while [enabled] is true; otherwise lets the platform close the
 * screen. Returns a `close` callback for the toolbar back arrow.
 */
@Composable
internal fun rememberVtopBackHandler(
    enabled: Boolean,
    onStepBack: (onUnhandled: () -> Unit) -> Unit,
): () -> Unit {
    val dispatcher = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher
    val currentOnStepBack by rememberUpdatedState(onStepBack)
    val callback = remember(dispatcher) {
        object : OnBackPressedCallback(false) {
            override fun handleOnBackPressed() = currentOnStepBack { close() }

            fun close() {
                isEnabled = false
                dispatcher?.onBackPressed()
            }
        }
    }
    callback.isEnabled = enabled
    DisposableEffect(dispatcher, callback) {
        dispatcher?.addCallback(callback)
        onDispose { callback.remove() }
    }
    return remember(callback) { callback::close }
}

@Composable
internal fun VtopWebSurface(
    state: VtopWebState,
    controller: VtopBrowserController,
    background: Color,
    onViewAttached: (generation: Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val browser = controller as VtopBrowser
    val currentOnViewAttached by rememberUpdatedState(onViewAttached)
    val generation = state.viewGeneration
    key(generation) {
        AndroidView(
            factory = { ctx ->
                browser.create(ctx, background.toArgb()).also { webView ->
                    webView.post {
                        if (browser.view === webView) currentOnViewAttached(generation)
                    }
                }
            },
            modifier = modifier,
        )
    }
}
