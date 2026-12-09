package vitapmate.features.wrapped

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asSkiaBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import platform.Foundation.NSCachesDirectory
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSUserDomainMask
import vitapmate.platform.Platform
import vitapmate.platform.writeFileBytes

internal actual fun encodeImagePng(image: ImageBitmap): ByteArray {
    val data = Image.makeFromBitmap(image.asSkiaBitmap()).encodeToData(EncodedImageFormat.PNG)
        ?: error("couldn't encode PNG")
    return data.bytes
}

@Composable
internal actual fun rememberShareWrappedCardPlatform(): suspend (ImageBitmap, String, String) -> Unit = remember {
    { image, semester, slide ->
        val safe = semester.replace(Regex("[^A-Za-z0-9_-]"), "_")
        val caches = NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, true).first() as String
        val path = "$caches/share/wrapped-$safe-$slide.png"
        withContext(Dispatchers.IO) {
            writeFileBytes(path, encodeImagePng(image))
        }
        Platform.actions.shareFile(path, "image/png", "VIT-AP Wrapped")
    }
}
