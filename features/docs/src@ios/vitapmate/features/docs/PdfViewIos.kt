@file:OptIn(ExperimentalForeignApi::class, BetaInteropApi::class)

package vitapmate.features.docs

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.autoreleasepool
import kotlinx.cinterop.useContents
import kotlinx.cinterop.usePinned
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorType
import org.jetbrains.skia.Image
import org.jetbrains.skia.ImageInfo
import platform.CoreGraphics.CGBitmapContextCreate
import platform.CoreGraphics.CGColorSpaceCreateDeviceRGB
import platform.CoreGraphics.CGColorSpaceRelease
import platform.CoreGraphics.CGContextRelease
import platform.CoreGraphics.CGContextScaleCTM
import platform.CoreGraphics.CGImageAlphaInfo
import platform.Foundation.NSURL
import platform.PDFKit.PDFDocument
import platform.PDFKit.PDFPage
import platform.PDFKit.kPDFDisplayBoxCropBox
import vitapmate.core.Doc
import vitapmate.data.Docs

internal actual fun openPdfDocument(doc: Doc): PdfDocument = IosPdfDocument(Docs.pathOf(doc) ?: error("can't open the file"))

/** An open PDF: page sizes up front, pages drawn one at a time (PDFKit isn't thread-safe) each time they scroll in. */
internal class IosPdfDocument(path: String) : PdfDocument {
    private val one = Dispatchers.IO.limitedParallelism(1)
    private val pages: List<PDFPage> = autoreleasepool {
        val pdf = PDFDocument(uRL = NSURL.fileURLWithPath(path))
        check(!pdf.isLocked()) { "the PDF needs a password" }
        (0uL until pdf.pageCount).mapNotNull { pdf.pageAtIndex(it) }
    }
    private val sizes = pages.map { it.shownSize() }

    override val ratios: List<Float> = sizes.map { (w, h) -> (w / h).toFloat() }

    override suspend fun renderPage(index: Int, widthPx: Int): ImageBitmap = withContext(one) {
        val (w, h) = sizes[index]
        autoreleasepool { pages[index].render(widthPx, (widthPx * h / w).toInt().coerceAtLeast(1)) }
    }

    /** Nothing to close: the pages go with this object. */
    override fun close() = Unit
}

/** The box is the page before its rotation, which drawWithBox applies. */
private fun PDFPage.shownSize(): Pair<Double, Double> = boundsForBox(kPDFDisplayBoxCropBox).useContents {
    if (rotation() % 180 != 0L) size.height to size.width else size.width to size.height
}

/** On white: a PDF page has no background. */
private fun PDFPage.render(width: Int, height: Int): ImageBitmap {
    val (w, h) = shownSize()
    val pixels = ByteArray(width * height * 4) { -1 }
    pixels.usePinned {
        val colors = CGColorSpaceCreateDeviceRGB()
        val context = CGBitmapContextCreate(it.addressOf(0), width.toULong(), height.toULong(), 8u, width.toULong() * 4u, colors, CGImageAlphaInfo.kCGImageAlphaNoneSkipLast.value)
        CGContextScaleCTM(context, width / w, height / h)
        drawWithBox(kPDFDisplayBoxCropBox, toContext = context)
        CGContextRelease(context)
        CGColorSpaceRelease(colors)
    }
    return Image.makeRaster(ImageInfo(width, height, ColorType.RGBA_8888, ColorAlphaType.OPAQUE), pixels, width * 4).toComposeImageBitmap()
}
