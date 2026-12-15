package vitapmate.ui

import androidx.compose.runtime.*
import androidx.compose.ui.graphics.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.SettingChange
import vitapmate.data.AppScope
import vitapmate.data.Settings
import vitapmate.data.offMain
import vitapmate.platform.PlatformLock
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.withPlatformLock

object AvatarPhoto {
    internal const val SIZE = 256
    private val cacheLock = PlatformLock()
    private var cachedPath: String? = null
    private var cachedBitmap: ImageBitmap? = null

    internal fun peek(path: String): ImageBitmap? = withPlatformLock(cacheLock) {
        if (cachedPath == path) cachedBitmap else null
    }

    internal suspend fun load(path: String): ImageBitmap? {
        peek(path)?.let { return it }
        val decoded = withContext(Dispatchers.IO) { decodeImageFile(path) }
        withPlatformLock(cacheLock) {
            cachedPath = path
            cachedBitmap = decoded
        }
        return decoded
    }

    fun clearCache() = withPlatformLock(cacheLock) {
        cachedPath = null
        cachedBitmap = null
    }

    fun remove() {
        clearCache()
        Settings.current.avatarPath?.let { AppScope.launch { offMain("ui", "avatar delete") { deleteFileIfExists(it) } } }
        Settings.set(SettingChange.AvatarPath(null))
    }

    internal suspend fun commitPath(path: String) {
        clearCache()
        Settings.current.avatarPath?.takeIf { it != path }?.let { offMain("ui", "avatar delete") { deleteFileIfExists(it) } }
        Settings.set(SettingChange.AvatarPath(path))
    }
}

@Composable
fun rememberAvatarBitmap(): State<ImageBitmap?> {
    val path = Settings.current.avatarPath
    return produceState<ImageBitmap?>(path?.let(AvatarPhoto::peek), path) {
        value = path?.let { AvatarPhoto.load(it) }
    }
}

internal expect fun decodeImageFile(path: String, longestSide: Int? = null): ImageBitmap?

/** Decodes an inline VTOP base64 image (without the `data:` prefix) off the main thread. */
expect fun decodeBase64Image(base64: String, longestSide: Int? = 256): ImageBitmap?

/** Opens the system's photo picker; [onPick] gets what saves the photo, or null when none was picked. */
@Composable
internal expect fun rememberAvatarPicker(onPick: (saveAvatar: (suspend () -> Unit)?) -> Unit): () -> Unit

/** Saves VTOP's photo (base64) as the avatar. */
@Composable
internal expect fun rememberSaveVtopAvatar(): suspend (String) -> Unit
