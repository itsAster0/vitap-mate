package vitapmate.features.wrapped

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal actual fun encodeImagePng(image: ImageBitmap): ByteArray = ByteArrayOutputStream().use { out ->
    image.asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, out)
    out.toByteArray()
}

@Composable
internal actual fun rememberShareWrappedCardPlatform(): suspend (ImageBitmap, String, String) -> Unit {
    val context = LocalContext.current
    return remember(context) {
        { image, semester, slide -> shareImageAndroid(context, image, semester, slide) }
    }
}

private suspend fun shareImageAndroid(context: Context, image: ImageBitmap, semester: String, slide: String) {
    val safe = semester.replace(Regex("[^A-Za-z0-9_-]"), "_")
    val file = withContext(Dispatchers.IO) {
        File(context.cacheDir, "share").apply { mkdirs() }.resolve("wrapped-$safe-$slide.png").also { f ->
            f.outputStream().use { image.asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
    }
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.logs", file)
    val send = Intent(Intent.ACTION_SEND)
        .setType("image/png")
        .putExtra(Intent.EXTRA_STREAM, uri)
        .putExtra(Intent.EXTRA_TEXT, PLAY_LINK)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    // The clip carries the read grant to the share sheet too, so it can preview the image.
    send.clipData = ClipData.newRawUri(file.name, uri)
    context.startActivity(Intent.createChooser(send, "Share"))
}
