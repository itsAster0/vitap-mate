package vitapmate.features.docs

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.os.ParcelFileDescriptor
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import java.util.concurrent.Executors
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.data.Docs

internal actual fun openPdfDocument(doc: Doc): PdfDocument = AndroidPdfDocument(Docs.open(doc))

/** An open PDF: page sizes up front, pages rendered one at a time on its own thread (PdfRenderer allows one). */
private class AndroidPdfDocument(fd: ParcelFileDescriptor) : PdfDocument {
    private val renderer = PdfRenderer(fd)
    private val executor = Executors.newSingleThreadExecutor()
    private val thread = executor.asCoroutineDispatcher()
    private val cache = object : LruCache<Int, Bitmap>(16 * 1024 * 1024) {
        override fun sizeOf(key: Int, value: Bitmap) = value.byteCount
    }

    override val ratios: List<Float> =
        (0 until renderer.pageCount).map { i -> renderer.openPage(i).use { it.width.toFloat() / it.height } }

    override suspend fun renderPage(index: Int, widthPx: Int): ImageBitmap {
        val bitmap = cache.get(index)?.takeIf { it.width >= widthPx } ?: withContext(thread) {
            renderer.openPage(index).use { page ->
                val rendered = Bitmap.createBitmap(widthPx, (widthPx / ratios[index]).toInt().coerceAtLeast(1), Bitmap.Config.ARGB_8888)
                rendered.eraseColor(Color.WHITE)
                page.render(rendered, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                rendered.also { cache.put(index, it) }
            }
        }
        return bitmap.asImageBitmap()
    }

    /** After any page being rendered, on the same thread. */
    override fun close() {
        cache.evictAll()
        executor.execute { renderer.close() }
        executor.shutdown()
    }
}
