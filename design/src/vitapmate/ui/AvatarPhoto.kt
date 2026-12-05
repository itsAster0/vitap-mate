package vitapmate.ui

import kotlinx.coroutines.launch
import vitapmate.core.SettingChange
import vitapmate.data.AppScope
import vitapmate.data.offMain
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.*
import java.io.File
import kotlin.math.min
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.data.Settings

object AvatarPhoto {
    private const val SIZE = 256

    suspend fun pick(context: Context, uri: Uri) = save(context) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
                val scale = min(info.size.width, info.size.height) / SIZE
                if (scale > 1) decoder.setTargetSize(info.size.width / scale, info.size.height / scale)
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            }
        } else {
            context.contentResolver.openInputStream(uri)?.use(BitmapFactory::decodeStream)
        }
    }

    suspend fun use(context: Context, bytes: ByteArray) = save(context) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size) }

    fun remove() {
        Settings.current.avatarPath?.let { AppScope.launch { offMain("ui", "avatar delete") { File(it).delete() } } }
        Settings.set(SettingChange.AvatarPath(null))
    }

    private suspend fun save(context: Context, decode: () -> Bitmap?) {
        val path = withContext(Dispatchers.IO) {
            val source = decode() ?: error("not an image")
            val side = min(source.width, source.height)
            val square = Bitmap.createBitmap(source, (source.width - side) / 2, (source.height - side) / 2, side, side)
            val scaled = Bitmap.createScaledBitmap(square, SIZE, SIZE, true)
            val file = File(context.filesDir, "avatar-${System.currentTimeMillis()}.webp")
            @Suppress("DEPRECATION") // WEBP_LOSSY needs API 30; WEBP is the same before it.
            val format = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) Bitmap.CompressFormat.WEBP_LOSSY else Bitmap.CompressFormat.WEBP
            file.outputStream().use { scaled.compress(format, 90, it) }
            file.path
        }
        Settings.current.avatarPath?.takeIf { it != path }?.let { offMain("ui", "avatar delete") { File(it).delete() } }
        Settings.set(SettingChange.AvatarPath(path))
    }
}

@Composable
fun rememberAvatarBitmap(): State<ImageBitmap?> {
    val path = Settings.current.avatarPath
    return produceState<ImageBitmap?>(null, path) {
        value = path?.let { withContext(Dispatchers.IO) { BitmapFactory.decodeFile(it)?.asImageBitmap() } }
    }
}
