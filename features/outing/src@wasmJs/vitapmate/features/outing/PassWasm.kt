package vitapmate.features.outing

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.ImageBitmap
import vitapmate.core.Doc
import vitapmate.core.FileLink
import vitapmate.data.Docs

@Composable
internal actual fun rememberPassPlatform(): PassPlatform = WasmPassPlatform

private object WasmPassPlatform : PassPlatform {
    override suspend fun downloadPass(
        id: String,
        source: String,
        flow: String,
        reuse: Boolean,
        link: suspend () -> FileLink,
    ): Pair<Doc, Boolean> = Docs.download(id, source, flow, reuse, link)
}

// shortcut: no in-app PDF pages on web; add a renderer (pdf.js) once a dependency is agreed.

/**
 * A page can't draw PDF pages without a PDF library, so the pass screen shows its error; the pass
 * is saved in Docs, whose "Open with…" opens it in the browser's own viewer to print or save.
 */
internal actual fun renderPassPdf(doc: Doc, widthPx: Int): List<ImageBitmap> =
    throw UnsupportedOperationException("PDF pages can't be drawn in the browser")
