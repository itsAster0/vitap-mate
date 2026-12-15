package vitapmate.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import java.io.File
import kotlin.math.min
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal actual fun decodeImageFile(path: String, longestSide: Int?): ImageBitmap? {
    val limit = longestSide?.takeIf { it > 0 } ?: return BitmapFactory.decodeFile(path)?.asImageBitmap()
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(path, bounds)
    val side = maxOf(bounds.outWidth, bounds.outHeight)
    if (side <= 0) return null
    var sample = 1
    while (side / sample > limit) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    return BitmapFactory.decodeFile(path, options)?.asImageBitmap()
}

actual fun decodeBase64Image(base64: String, longestSide: Int?): ImageBitmap? {
    if (base64.isBlank()) return null
    val bytes = runCatching { Base64.decode(base64, Base64.DEFAULT) }.getOrNull() ?: return null
    val limit = longestSide?.takeIf { it > 0 } ?: return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    val side = maxOf(bounds.outWidth, bounds.outHeight)
    if (side <= 0) return null
    var sample = 1
    while (side / sample > limit) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
}

suspend fun AvatarPhoto.pick(context: Context, uri: Uri) = saveAvatar(context) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
            val scale = min(info.size.width, info.size.height) / AvatarPhoto.SIZE
            if (scale > 1) decoder.setTargetSize(info.size.width / scale, info.size.height / scale)
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        }
    } else {
        context.contentResolver.openInputStream(uri)?.use(BitmapFactory::decodeStream)
    }
}

suspend fun AvatarPhoto.use(context: Context, bytes: ByteArray) =
    saveAvatar(context) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size) }

@Composable
internal actual fun rememberAvatarPicker(onPick: (saveAvatar: (suspend () -> Unit)?) -> Unit): () -> Unit {
    val context = LocalContext.current
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) {
            onPick(null)
        } else {
            onPick { AvatarPhoto.pick(context, uri) }
        }
    }
    return { picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
}

@Composable
internal actual fun rememberSaveVtopAvatar(): suspend (String) -> Unit {
    val context = LocalContext.current
    return { base64 ->
        AvatarPhoto.use(context, Base64.decode(base64, Base64.DEFAULT))
    }
}

private suspend fun saveAvatar(context: Context, decode: () -> Bitmap?) {
    val path = withContext(Dispatchers.IO) {
        val source = decode() ?: error("not an image")
        val side = min(source.width, source.height)
        val square = Bitmap.createBitmap(source, (source.width - side) / 2, (source.height - side) / 2, side, side)
        if (square !== source) source.recycle()
        val scaled = Bitmap.createScaledBitmap(square, AvatarPhoto.SIZE, AvatarPhoto.SIZE, true)
        if (scaled !== square) square.recycle()
        val file = File(context.filesDir, "avatar-${System.currentTimeMillis()}.webp")
        try {
            @Suppress("DEPRECATION") // WEBP_LOSSY needs API 30; WEBP is the same before it.
            val format = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) Bitmap.CompressFormat.WEBP_LOSSY else Bitmap.CompressFormat.WEBP
            file.outputStream().use { scaled.compress(format, 90, it) }
        } finally {
            scaled.recycle()
        }
        file.path
    }
    AvatarPhoto.commitPath(path)
}
