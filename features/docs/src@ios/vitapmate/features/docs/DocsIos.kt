@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.features.docs

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.readBytes
import kotlinx.cinterop.useContents
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.jetbrains.skia.Image
import platform.CoreGraphics.CGRectMake
import platform.CoreGraphics.CGSizeMake
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.UIKit.UIDocumentPickerDelegateProtocol
import platform.UIKit.UIDocumentPickerViewController
import platform.UIKit.UIGraphicsImageRenderer
import platform.UIKit.UIGraphicsImageRendererFormat
import platform.UIKit.UIImage
import platform.UniformTypeIdentifiers.UTTypeImage
import platform.UniformTypeIdentifiers.UTTypePDF
import platform.UniformTypeIdentifiers.UTTypeSpreadsheet
import platform.UniformTypeIdentifiers.UTTypeText
import platform.darwin.NSObject
import vitapmate.core.Doc
import vitapmate.core.MessTable
import vitapmate.data.Docs
import vitapmate.data.attempt
import vitapmate.data.messTables
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.platform.Platform
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.readFileBytes
import vitapmate.platform.topViewController
import vitapmate.ui.showToast

private const val MAX_IMAGE_SIDE = 4096

/** iOS has no back button: the selection bar's own button ends a selection. */
@Composable
internal actual fun DocsBackHandler(enabled: Boolean, onBack: () -> Unit) = Unit

@Composable
internal actual fun rememberDocImportPicker(onImported: (Doc) -> Unit): () -> Unit {
    val scope = rememberCoroutineScope()
    val currentOnImported by rememberUpdatedState(onImported)
    return rememberFilePicker { url ->
        scope.launch {
            attempt {
                flow("docs.import") { f ->
                    if (url == null) return@flow Log.info(SRC, "import cancelled", f)
                    val file = stage(url)
                    val doc = try {
                        file.saveToDocs(f)
                    } finally {
                        file.delete()
                    }
                    Log.info(SRC, "imported", f, mapOf("kind" to doc.kind.name, "bytes" to "${doc.size}", "count" to "${Docs.docs.size}"))
                    currentOnImported(doc)
                }
            }.onFailure { e ->
                Log.warn(SRC, "import failed: ${e::class.simpleName}")
                showToast("Couldn't add that file", "Please try another file.")
            }
        }
    }
}

@Composable
internal actual fun rememberMessImportPicker(onPicked: (String) -> Unit): () -> Unit =
    rememberFilePicker { url -> url?.absoluteString?.let(onPicked) }

@Composable
internal actual fun rememberStageMessFile(): suspend (String) -> StagedMessFile =
    remember { { uri -> stage(NSURL.URLWithString(uri) ?: error("not a file")) } }

/** The kinds of file Docs shows. [onPicked] gets the app's own copy of the file, or null when cancelled. */
@Composable
private fun rememberFilePicker(onPicked: (NSURL?) -> Unit): () -> Unit {
    val current by rememberUpdatedState(onPicked)
    // Remembered, since the picker holds its delegate weakly.
    val delegate = remember { PickerDelegate { current(it) } }
    return remember(delegate) {
        {
            val picker = UIDocumentPickerViewController(forOpeningContentTypes = listOf(UTTypePDF, UTTypeImage, UTTypeText, UTTypeSpreadsheet), asCopy = true)
            picker.delegate = delegate
            topViewController()?.presentViewController(picker, animated = true, completion = null)
        }
    }
}

private class PickerDelegate(private val onPicked: (NSURL?) -> Unit) : NSObject(), UIDocumentPickerDelegateProtocol {
    override fun documentPicker(controller: UIDocumentPickerViewController, didPickDocumentsAtURLs: List<*>) =
        onPicked(didPickDocumentsAtURLs.firstOrNull() as? NSURL)

    override fun documentPickerWasCancelled(controller: UIDocumentPickerViewController) = onPicked(null)
}

/** Reads the file at once: one shared from another app may only be readable now. */
internal suspend fun stage(url: NSURL): StagedMessFile = withContext(Dispatchers.IO) {
    val path = url.path ?: error("not a file")
    val scoped = url.startAccessingSecurityScopedResource()
    try {
        IosStagedMessFile(path, readFileBytes(path) ?: error("can't read the file"))
    } finally {
        if (scoped) url.stopAccessingSecurityScopedResource()
    }
}

private class IosStagedMessFile(private val path: String, private val bytes: ByteArray) : StagedMessFile {
    override val name: String = path.substringAfterLast('/')

    // shortcut: like core's messTables, no spreadsheets on iOS yet; read [bytes] once core can.
    override suspend fun readTables(): List<MessTable>? = null

    override suspend fun saveToDocs(flow: String): Doc = Docs.save(name, Docs.mimeOf(name), bytes, "import", flow = flow)

    /** Only the picker's copy, never another app's file. */
    override fun delete() {
        if (path.removePrefix("/private").startsWith(NSTemporaryDirectory().removePrefix("/private"))) deleteFileIfExists(path)
    }
}

@Composable
internal actual fun rememberDocExternalOpener(): (Doc) -> Unit = ::openDocExternally

@Composable
internal actual fun rememberSingleDocSharer(): (Doc) -> Unit = { doc -> shareDocs(listOf(doc)) }

@Composable
internal actual fun rememberMultiDocSharer(): (List<Doc>) -> Unit = ::shareDocs

/** Quick Look, whose share button also reaches the apps that open the file. */
private fun openDocExternally(doc: Doc) {
    val path = Docs.pathOf(doc)
    if (path == null || !Platform.actions.openFile(path, Docs.mimeOf(doc.file))) showMissing()
}

private fun shareDocs(docs: List<Doc>) {
    val paths = docs.mapNotNull(Docs::pathOf)
    val doc = docs.singleOrNull()
    val shared = when {
        paths.size < docs.size -> false
        doc != null -> Platform.actions.shareFile(paths.single(), Docs.mimeOf(doc.file), doc.name)
        else -> Platform.actions.shareFiles(paths, "*/*", "${docs.size} documents")
    }
    if (!shared) showMissing()
}

private fun showMissing() = showToast("File missing", "It's no longer in your download folder.")

internal actual fun canOpenDoc(doc: Doc): Boolean = Docs.exists(doc)

internal actual fun loadDocImage(doc: Doc): ImageBitmap = decodeImage(Docs.readBytes(doc)) { Docs.pathOf(doc) }

/** Skia decodes most pictures; UIImage reads the rest (an iPhone's HEIC photos) and shrinks large ones. */
internal fun decodeImage(bytes: ByteArray, path: () -> String?): ImageBitmap {
    val image = runCatching { Image.makeFromEncoded(bytes) }.getOrNull()?.takeIf { maxOf(it.width, it.height) <= MAX_IMAGE_SIDE }
        ?: Image.makeFromEncoded(shrunkPng(path()?.let(UIImage::imageWithContentsOfFile) ?: error("not an image")))
    return image.toComposeImageBitmap()
}

private fun shrunkPng(image: UIImage): ByteArray {
    val (w, h) = image.size.useContents { width * image.scale to height * image.scale }
    val shrink = minOf(1.0, MAX_IMAGE_SIDE / maxOf(w, h))
    val format = UIGraphicsImageRendererFormat().apply { scale = 1.0 }
    val png = UIGraphicsImageRenderer(CGSizeMake(w * shrink, h * shrink), format).PNGDataWithActions {
        image.drawInRect(CGRectMake(0.0, 0.0, w * shrink, h * shrink))
    }
    return png.bytes!!.readBytes(png.length.toInt())
}

internal actual fun loadDocText(doc: Doc): String = Docs.readBytes(doc).decodeToString().take(1_000_000)

internal actual fun loadDocSpreadsheet(doc: Doc): Map<String, List<List<String>>> = messTables(doc).associate { it.name to it.rows }
