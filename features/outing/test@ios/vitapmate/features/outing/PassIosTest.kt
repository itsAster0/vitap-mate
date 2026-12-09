@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.features.outing

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlinx.cinterop.ExperimentalForeignApi
import platform.CoreGraphics.CGRectMake
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.Foundation.NSUUID
import platform.UIKit.UIColor
import platform.UIKit.UIGraphicsPDFRenderer
import platform.UIKit.UIRectFill
import vitapmate.platform.deleteFileIfExists

class PassIosTest {
    @Test fun everyPageIsDrawnUprightOnWhite() {
        val path = NSTemporaryDirectory() + NSUUID().UUIDString
        UIGraphicsPDFRenderer(CGRectMake(0.0, 0.0, 100.0, 200.0)).writePDFToURL(NSURL.fileURLWithPath(path), withActions = { context ->
            repeat(2) {
                context!!.beginPage()
                UIColor.blackColor.setFill()
                UIRectFill(CGRectMake(0.0, 0.0, 100.0, 100.0))
            }
        }, error = null)
        val pages = try {
            renderPdf(path, 300)
        } finally {
            deleteFileIfExists(path)
        }
        assertEquals(listOf(300 to 600, 300 to 600), pages.map { it.width to it.height })
        val pixels = pages.last().toPixelMap()
        assertNotEquals(Color.White, pixels[150, 150])
        assertEquals(Color.White, pixels[150, 450])
    }
}
