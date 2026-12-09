@file:OptIn(ExperimentalForeignApi::class, BetaInteropApi::class)

package vitapmate.features.outing

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.autoreleasepool
import kotlinx.cinterop.useContents
import kotlinx.cinterop.usePinned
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
import vitapmate.core.FileLink
import vitapmate.data.Docs

@Composable
internal actual fun rememberPassPlatform(): PassPlatform = IosPassPlatform

private object IosPassPlatform : PassPlatform {
    override suspend fun downloadPass(
        id: String,
        source: String,
        flow: String,
        reuse: Boolean,
        link: suspend () -> FileLink,
    ): Pair<Doc, Boolean> = Docs.download(id, source, flow, reuse, link)
}

internal actual fun renderPassPdf(doc: Doc, widthPx: Int): List<ImageBitmap> =
    renderPdf(Docs.pathOf(doc) ?: error("can't open the file"), widthPx)

internal fun renderPdf(path: String, widthPx: Int): List<ImageBitmap> = autoreleasepool {
    val pdf = PDFDocument(uRL = NSURL.fileURLWithPath(path))
    check(!pdf.isLocked()) { "the PDF needs a password" }
    (0uL until pdf.pageCount).mapNotNull { pdf.pageAtIndex(it) }.map { it.render(widthPx) }
}

// Features can't share code with each other; docs' PdfViewIos.kt draws its pages the same way.
private fun PDFPage.render(width: Int): ImageBitmap {
    // The box is the page before its rotation, which drawWithBox applies.
    val sideways = rotation() % 180 != 0L
    val (w, h) = boundsForBox(kPDFDisplayBoxCropBox).useContents { if (sideways) size.height to size.width else size.width to size.height }
    val height = (width * h / w).toInt().coerceAtLeast(1)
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
