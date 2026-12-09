@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.ui

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFails
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlinx.cinterop.ExperimentalForeignApi
import platform.CoreGraphics.CGRectMake
import platform.CoreGraphics.CGSizeMake
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUUID
import platform.UIKit.UIColor
import platform.UIKit.UIGraphicsImageRenderer
import platform.UIKit.UIRectFill
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.writeFileBytes

class AvatarIosTest {
    @Test fun photosBecomeSquarePngsThatDecode() {
        val photo = UIGraphicsImageRenderer(CGSizeMake(300.0, 100.0)).PNGDataWithActions {
            UIColor.redColor.setFill()
            UIRectFill(CGRectMake(0.0, 0.0, 300.0, 100.0))
        }
        val path = NSTemporaryDirectory() + NSUUID().UUIDString
        writeFileBytes(path, squarePng(photo))
        val image = assertNotNull(decodeImageFile(path))
        assertEquals(AvatarPhoto.SIZE to AvatarPhoto.SIZE, image.width to image.height)
        writeFileBytes(path, byteArrayOf(1, 2, 3))
        assertNull(decodeImageFile(path))
        deleteFileIfExists(path)
        assertFails { squarePng(byteArrayOf(1, 2, 3).toData()) }
    }
}
