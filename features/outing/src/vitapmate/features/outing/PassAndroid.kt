package vitapmate.features.outing

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color as AndroidColor
import android.graphics.pdf.PdfRenderer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import vitapmate.core.Doc
import vitapmate.core.FileLink
import vitapmate.data.Docs

@Composable
internal fun rememberPassPlatform(): PassPlatform {
    val context = LocalContext.current
    return remember(context) { AndroidPassPlatform(context) }
}

private class AndroidPassPlatform(private val context: Context) : PassPlatform {
    override suspend fun downloadPass(
        id: String,
        source: String,
        flow: String,
        reuse: Boolean,
        link: suspend () -> FileLink,
    ): Pair<Doc, Boolean> = Docs.download(context, id, source, flow, reuse, link)
}

/** Each page of [doc] [widthPx] pixels wide, on white (a PDF page has no background). */
internal fun renderPassPdf(doc: Doc, widthPx: Int): List<ImageBitmap> =
    PdfRenderer(Docs.open(doc)).use { pdf ->
        (0 until pdf.pageCount).map { i ->
            pdf.openPage(i).use { page ->
                val height = (widthPx.toLong() * page.height / page.width.coerceAtLeast(1)).toInt().coerceAtLeast(1)
                Bitmap.createBitmap(widthPx, height, Bitmap.Config.ARGB_8888).apply {
                    eraseColor(AndroidColor.WHITE)
                    page.render(this, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                }.asImageBitmap()
            }
        }
    }
