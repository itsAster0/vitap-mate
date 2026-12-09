@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.data

import kotlinx.cinterop.ExperimentalForeignApi
import platform.Foundation.NSFileManager
import platform.Foundation.NSFileSize
import platform.Foundation.NSFileType
import platform.Foundation.NSFileTypeRegular
import platform.Foundation.NSNumber
import vitapmate.core.FolderFile
import vitapmate.platform.PlatformLock
import vitapmate.platform.absolutePath
import vitapmate.platform.fileExists
import vitapmate.platform.makeFolder
import vitapmate.platform.withPlatformLock
import vitapmate.platform.writeFileBytes

/**
 * `Documents/vitapmate`. A file's URI is its path in Documents (`vitapmate/pass.pdf`), as the
 * Documents folder itself moves with app updates.
 */
actual object Downloads {
    private const val SUBDIR = "vitapmate"
    private val lock = PlatformLock()

    actual fun label(): String = "On My iPhone"

    internal fun save(name: String, bytes: ByteArray): String = withPlatformLock(lock) {
        freeUri(name).also { writeFileBytes(it, bytes) }
    }

    /** Moves the finished download at [path] in as [name]. */
    internal fun adopt(path: String, name: String): String = withPlatformLock(lock) {
        makeFolder(absolutePath(SUBDIR))
        freeUri(name).also {
            check(NSFileManager.defaultManager.moveItemAtPath(path, toPath = absolutePath(it), error = null)) { "can't save the file" }
        }
    }

    /** Every file in the folder, or null when it can't be read. */
    internal fun list(): List<FolderFile>? {
        val dir = absolutePath(SUBDIR)
        makeFolder(dir)
        return NSFileManager.defaultManager.contentsOfDirectoryAtPath(dir, error = null)?.filterIsInstance<String>()?.mapNotNull { name ->
            val about = NSFileManager.defaultManager.attributesOfItemAtPath("$dir/$name", error = null)
            if (name.startsWith(".") || about?.get(NSFileType) != NSFileTypeRegular) return@mapNotNull null
            FolderFile("$SUBDIR/$name", name, (about?.get(NSFileSize) as? NSNumber)?.longLongValue ?: 0L)
        }
    }

    private fun freeUri(name: String): String {
        val stem = name.substringBeforeLast('.')
        val ext = name.substringAfterLast('.', "").let { if (it.isEmpty()) "" else ".$it" }
        return generateSequence(0) { it + 1 }
            .map { n -> "$SUBDIR/" + if (n == 0) name else "$stem ($n)$ext" }
            .first { !fileExists(it) }
    }
}
