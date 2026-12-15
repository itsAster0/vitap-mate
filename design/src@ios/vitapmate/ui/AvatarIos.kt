@file:OptIn(ExperimentalForeignApi::class, BetaInteropApi::class, ExperimentalEncodingApi::class)

package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.io.encoding.Base64
import kotlin.io.encoding.ExperimentalEncodingApi
import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.readBytes
import kotlinx.cinterop.useContents
import kotlinx.cinterop.usePinned
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import platform.CoreGraphics.CGRectMake
import platform.CoreGraphics.CGSizeMake
import platform.Foundation.NSData
import platform.Foundation.NSItemProvider
import platform.Foundation.dataWithBytes
import platform.PhotosUI.PHPickerConfiguration
import platform.PhotosUI.PHPickerFilter
import platform.PhotosUI.PHPickerResult
import platform.PhotosUI.PHPickerViewController
import platform.PhotosUI.PHPickerViewControllerDelegateProtocol
import platform.UIKit.UIGraphicsImageRenderer
import platform.UIKit.UIGraphicsImageRendererFormat
import platform.UIKit.UIImage
import platform.darwin.NSObject
import vitapmate.platform.nowMs
import vitapmate.platform.readFileBytes
import vitapmate.platform.topViewController
import vitapmate.platform.writeFileBytes

internal actual fun decodeImageFile(path: String, longestSide: Int?): ImageBitmap? =
    readFileBytes(path)?.let { bytes -> decodeImageBytes(bytes, longestSide) }

actual fun decodeBase64Image(base64: String, longestSide: Int?): ImageBitmap? {
    if (base64.isBlank()) return null
    val bytes = runCatching { Base64.Mime.withPadding(Base64.PaddingOption.PRESENT_OPTIONAL).decode(base64) }.getOrNull() ?: return null
    return decodeImageBytes(bytes, longestSide)
}

private fun decodeImageBytes(bytes: ByteArray, longestSide: Int?): ImageBitmap? =
    runCatching {
        val image = org.jetbrains.skia.Image.makeFromEncoded(bytes)
        val limit = longestSide?.takeIf { it > 0 }
        val side = maxOf(image.width, image.height)
        if (limit == null || side <= limit) {
            image.toComposeImageBitmap()
        } else {
            val scale = limit.toFloat() / side.toFloat()
            val w = (image.width * scale).toInt().coerceAtLeast(1)
            val h = (image.height * scale).toInt().coerceAtLeast(1)
            val dst = org.jetbrains.skia.Bitmap().apply { allocN32Pixels(w, h) }
            val pixels = dst.peekPixels() ?: return@runCatching image.toComposeImageBitmap()
            image.scalePixels(pixels, org.jetbrains.skia.SamplingMode.LINEAR, true)
            org.jetbrains.skia.Image.makeFromBitmap(dst).toComposeImageBitmap()
        }
    }.getOrNull()

/** The system's picker shows the library from its own process, so it needs no photo permission. */
@Composable
internal actual fun rememberAvatarPicker(onPick: (saveAvatar: (suspend () -> Unit)?) -> Unit): () -> Unit {
    val latest = rememberUpdatedState(onPick)
    // Remembered, since the picker holds its delegate weakly.
    val delegate = remember {
        PickerDelegate { provider -> latest.value(provider?.let { { saveAvatar(imageData(it)) } }) }
    }
    return {
        val picker = PHPickerViewController(PHPickerConfiguration().apply { filter = PHPickerFilter.imagesFilter })
        picker.delegate = delegate
        topViewController()?.presentViewController(picker, animated = true, completion = null)
    }
}

@Composable
internal actual fun rememberSaveVtopAvatar(): suspend (String) -> Unit = { base64 ->
    // VTOP's base64 may be wrapped in lines, which Mime skips.
    saveAvatar(Base64.Mime.withPadding(Base64.PaddingOption.PRESENT_OPTIONAL).decode(base64).toData())
}

private class PickerDelegate(private val onPicked: (NSItemProvider?) -> Unit) : NSObject(), PHPickerViewControllerDelegateProtocol {
    override fun picker(picker: PHPickerViewController, didFinishPicking: List<*>) {
        picker.dismissViewControllerAnimated(true, completion = null)
        onPicked((didFinishPicking.firstOrNull() as? PHPickerResult)?.itemProvider)
    }
}

private suspend fun imageData(provider: NSItemProvider): NSData = suspendCancellableCoroutine { waiting ->
    provider.loadDataRepresentationForTypeIdentifier("public.image") { data, _ ->
        if (data != null) waiting.resume(data) else waiting.resumeWithException(IllegalStateException("not an image"))
    }
}

/** Crops the photo to a square PNG in Documents and saves its name: the folder's own path changes with app updates. */
internal suspend fun saveAvatar(photo: NSData) {
    val name = withContext(Dispatchers.IO) { "avatar-${nowMs()}.png".also { writeFileBytes(it, squarePng(photo)) } }
    AvatarPhoto.commitPath(name)
}

/** UIImage, not Skia, since it also reads HEIC and turns photos the right way up. */
internal fun squarePng(photo: NSData): ByteArray {
    val image = UIImage.imageWithData(photo) ?: error("not an image")
    val side = AvatarPhoto.SIZE.toDouble()
    val format = UIGraphicsImageRendererFormat().apply { scale = 1.0 }
    val png = UIGraphicsImageRenderer(CGSizeMake(side, side), format).PNGDataWithActions {
        image.size.useContents {
            val fill = side / minOf(width, height)
            val (w, h) = width * fill to height * fill
            image.drawInRect(CGRectMake((side - w) / 2, (side - h) / 2, w, h))
        }
    }
    return png.bytes!!.readBytes(png.length.toInt())
}

internal fun ByteArray.toData(): NSData = if (isEmpty()) NSData() else usePinned { NSData.dataWithBytes(it.addressOf(0), size.toULong()) }
