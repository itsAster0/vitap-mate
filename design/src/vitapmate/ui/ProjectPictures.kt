package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.data.AppCore
import vitapmate.data.orNull
import vitapmate.observability.flow
import vitapmate.platform.PlatformLock
import vitapmate.platform.withPlatformLock

object ProjectPictures {
    private const val MAX_ENTRIES = 12
    private const val LONGEST_SIDE = 768
    private val cacheLock = PlatformLock()
    private val cache = LinkedHashMap<String, ImageBitmap>()

    fun peek(icon: String): ImageBitmap? = withPlatformLock(cacheLock) {
        val hit = cache.remove(icon) ?: return@withPlatformLock null
        cache[icon] = hit
        hit
    }

    suspend fun load(icon: String): ImageBitmap? {
        peek(icon)?.let { return it }
        val core = orNull { AppCore.await() } ?: return null
        val path = orNull { withContext(Dispatchers.IO) { core.cachedCommunityIcon(icon) } }
            ?: flow("community.icon") { f ->
                orNull { withContext(Dispatchers.IO) { core.fetchCommunityIcon(f, icon) } }
            }
            ?: return null
        val decoded = orNull { withContext(Dispatchers.IO) { decodeImageFile(path, LONGEST_SIDE) } } ?: return null
        withPlatformLock(cacheLock) {
            cache.remove(icon)
            cache[icon] = decoded
            while (cache.size > MAX_ENTRIES) {
                val oldest = cache.keys.firstOrNull() ?: break
                cache.remove(oldest)
            }
        }
        return decoded
    }

    fun clearCache() = withPlatformLock(cacheLock) {
        cache.clear()
    }
}

@Composable
fun rememberProjectPicture(icon: String?): ImageBitmap? =
    produceState<ImageBitmap?>(icon?.let(ProjectPictures::peek), icon) {
        value = icon?.let { ProjectPictures.load(it) }
    }.value
