@file:OptIn(ExperimentalForeignApi::class)
@file:Suppress("CAST_NEVER_SUCCEEDS") // A Kotlin String is an NSString on Apple platforms.

package vitapmate.data

import kotlinx.cinterop.ExperimentalForeignApi
import platform.CoreGraphics.CGRectMake
import platform.Foundation.NSString
import platform.Foundation.NSURL
import platform.UIKit.NSFontAttributeName
import platform.UIKit.NSForegroundColorAttributeName
import platform.UIKit.NSLineBreakByTruncatingTail
import platform.UIKit.NSMutableParagraphStyle
import platform.UIKit.NSParagraphStyleAttributeName
import platform.UIKit.UIColor
import platform.UIKit.UIFont
import platform.UIKit.UIGraphicsPDFRenderer
import platform.UIKit.UIGraphicsPDFRendererContext
import platform.UIKit.UIRectFill
import platform.UIKit.drawInRect

internal object IosPdf {
    fun write(path: String, title: String, lines: List<String>, tables: List<PdfTable>) {
        val renderer = UIGraphicsPDFRenderer(CGRectMake(0.0, 0.0, PDF_WIDTH.toDouble(), PDF_HEIGHT.toDouble()))
        val written = renderer.writePDFToURL(NSURL.fileURLWithPath(path), withActions = { context -> context?.let { Canvas(it).draw(title, lines, tables) } }, error = null)
        check(written) { "can't write the PDF" }
    }

    private class Canvas(private val context: UIGraphicsPDFRendererContext) : PdfCanvas {
        private val oneLine = NSMutableParagraphStyle().apply { setLineBreakMode(NSLineBreakByTruncatingTail) }

        override fun newPage() = context.beginPage()

        override fun text(text: String, x: Float, y: Float, width: Float, size: Float, bold: Boolean, argb: Int) {
            val font = if (bold) UIFont.boldSystemFontOfSize(size.toDouble()) else UIFont.systemFontOfSize(size.toDouble())
            (text as NSString).drawInRect(
                CGRectMake(x.toDouble(), y - font.ascender, width.toDouble(), font.lineHeight),
                withAttributes = mapOf(NSFontAttributeName to font, NSForegroundColorAttributeName to color(argb), NSParagraphStyleAttributeName to oneLine),
            )
        }

        override fun rule(fromX: Float, toX: Float, y: Float, argb: Int) {
            color(argb).setFill()
            UIRectFill(CGRectMake(fromX.toDouble(), y - 0.25, (toX - fromX).toDouble(), 0.5))
        }

        private fun color(argb: Int): UIColor {
            fun part(shift: Int) = (argb ushr shift and 0xFF) / 255.0
            return UIColor(red = part(16), green = part(8), blue = part(0), alpha = part(24))
        }
    }
}
