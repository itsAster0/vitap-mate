@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.features.docs

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFails
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.readBytes
import kotlinx.coroutines.runBlocking
import platform.CoreGraphics.CGRectMake
import platform.CoreGraphics.CGSizeMake
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.Foundation.NSUUID
import platform.PDFKit.PDFDocument
import platform.UIKit.UIColor
import platform.UIKit.UIGraphicsImageRenderer
import platform.UIKit.UIGraphicsImageRendererFormat
import platform.UIKit.UIGraphicsPDFRenderer
import platform.UIKit.UIRectFill
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.fileExists
import vitapmate.platform.writeFileBytes

class DocsIosTest {
    private val path = NSTemporaryDirectory() + NSUUID().UUIDString

    @AfterTest fun delete() {
        deleteFileIfExists(path)
    }

    /** A 100×200 page, red in its top left quarter. */
    private fun writePdf(rotation: Long) {
        val url = NSURL.fileURLWithPath(path)
        UIGraphicsPDFRenderer(CGRectMake(0.0, 0.0, 100.0, 200.0)).writePDFToURL(url, withActions = { context ->
            context!!.beginPage()
            UIColor.redColor.setFill()
            UIRectFill(CGRectMake(0.0, 0.0, 50.0, 100.0))
        }, error = null)
        val pdf = PDFDocument(uRL = url)
        pdf.pageAtIndex(0u)!!.setRotation(rotation)
        assertTrue(pdf.writeToURL(url))
    }

    private fun corners(rotation: Long): Pair<Float, List<Boolean>> {
        writePdf(rotation)
        val pdf = IosPdfDocument(path)
        val page = runBlocking { pdf.renderPage(0, 300) }
        assertEquals(300, page.width)
        val pixels = page.toPixelMap()
        val red = listOf(0.25f to 0.25f, 0.75f to 0.25f, 0.25f to 0.75f, 0.75f to 0.75f).map { (x, y) ->
            val color = pixels[(x * page.width).toInt(), (y * page.height).toInt()]
            if (color != Color.White) assertTrue(color.red > 0.9f && color.blue < 0.3f, "$color")
            color != Color.White
        }
        return pdf.ratios.single() to red
    }

    @Test fun pdfPagesAreUprightOnWhite() = assertEquals(0.5f to listOf(true, false, false, false), corners(0))

    @Test fun turnedPdfPagesKeepTheirShape() = assertEquals(2f to listOf(false, true, false, false), corners(90))

    @Test fun brokenPdfsFail() {
        assertFails { IosPdfDocument(path) }
        writeFileBytes(path, "not a pdf".encodeToByteArray())
        assertFails { IosPdfDocument(path) }
    }

    @Test fun largeImagesShrinkAndBrokenOnesFail() {
        val format = UIGraphicsImageRendererFormat().apply { scale = 1.0 }
        val png = UIGraphicsImageRenderer(CGSizeMake(5000.0, 50.0), format).PNGDataWithActions {}
        val bytes = png.bytes!!.readBytes(png.length.toInt())
        writeFileBytes(path, bytes)
        assertEquals(4096, decodeImage(bytes) { path }.width)
        writeFileBytes(path, ByteArray(10))
        assertFails { decodeImage(ByteArray(10)) { path } }
    }

    @Test fun pickedCopyIsReadAtOnceThenDeleted() = runBlocking {
        writeFileBytes(path, byteArrayOf(1))
        val staged = stage(NSURL.fileURLWithPath(path))
        assertEquals(path.substringAfterLast('/'), staged.name)
        assertTrue(fileExists(path))
        staged.delete()
        assertFalse(fileExists(path))
    }
}
