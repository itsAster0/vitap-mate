@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.features.login

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.window.DialogProperties
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.readBytes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import platform.Foundation.NSData
import platform.Foundation.NSURL
import platform.Foundation.dataWithContentsOfURL
import platform.UIKit.UIDocumentPickerDelegateProtocol
import platform.UIKit.UIDocumentPickerViewController
import platform.UniformTypeIdentifiers.UTTypeJSON
import platform.UniformTypeIdentifiers.UTTypePlainText
import platform.darwin.NSObject
import vitapmate.observability.Log
import vitapmate.platform.Platform
import vitapmate.platform.topViewController

@Composable
internal actual fun rememberJsonFilePicker(onPicked: (ByteArray?) -> Unit): () -> Unit {
    val scope = rememberCoroutineScope()
    val currentOnPicked by rememberUpdatedState(onPicked)
    // Remembered because UIDocumentPickerViewController holds its delegate weakly.
    val delegate = remember(scope) {
        JsonDocumentPickerDelegate { url ->
            scope.launch {
                val bytes = try {
                    withContext(Dispatchers.IO) { readPickedUrl(url) }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.warn("ui.gmail", "client file unreadable: ${e::class.simpleName}")
                    null
                }
                currentOnPicked(bytes)
            }
        }
    }
    return remember(delegate) {
        {
            val picker = UIDocumentPickerViewController(
                forOpeningContentTypes = listOf(UTTypeJSON, UTTypePlainText),
                asCopy = true,
            )
            picker.delegate = delegate
            topViewController()?.presentViewController(picker, animated = true, completion = null)
        }
    }
}

@Composable
internal actual fun rememberBrowserOpener(): (String) -> Boolean = remember {
    { url ->
        val opened = Platform.actions.openUrl(url)
        if (!opened) copy("Link (no browser found)", url)
        opened
    }
}

internal actual fun fullScreenDialogProperties(): DialogProperties =
    DialogProperties(usePlatformDefaultWidth = false)

private fun readPickedUrl(url: NSURL): ByteArray? {
    val scoped = url.startAccessingSecurityScopedResource()
    return try {
        val data = NSData.dataWithContentsOfURL(url) ?: return null
        data.bytes?.readBytes(data.length.toInt()) ?: ByteArray(0)
    } finally {
        if (scoped) url.stopAccessingSecurityScopedResource()
    }
}

private class JsonDocumentPickerDelegate(
    private val onPicked: (NSURL) -> Unit,
) : NSObject(), UIDocumentPickerDelegateProtocol {
    override fun documentPicker(controller: UIDocumentPickerViewController, didPickDocumentsAtURLs: List<*>) {
        val url = didPickDocumentsAtURLs.firstOrNull() as? NSURL ?: return
        onPicked(url)
    }
}
