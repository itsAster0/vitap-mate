@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.data

import kotlin.js.ExperimentalWasmJsInterop
import kotlin.js.JsAny
import vitapmate.core.FolderFile
import vitapmate.host.WEB_FILES_DIR
import vitapmate.host.WebIndexedDb
import vitapmate.host.toJsUint8Array
import vitapmate.platform.PlatformLock
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.fileExists
import vitapmate.platform.readFileBytes
import vitapmate.platform.withPlatformLock
import vitapmate.platform.writeFileBytes

/**
 * Web download library backed by [WebIndexedDb] (`vitapmate/<name>`) for offline access inside Docs,
 * plus [triggerDownload] to hand files to the browser's native download manager via a Blob `<a download>`.
 */
actual object Downloads {
    private const val SUBDIR = "vitapmate"
    private val lock = PlatformLock()

    actual fun label(): String = "Browser Downloads"

    internal fun save(name: String, bytes: ByteArray): String = withPlatformLock(lock) {
        freeUri(name).also { writeFileBytes(it, bytes) }
    }

    /** Moves the finished temporary download at [tmpPath] into the downloads library as [name]. */
    internal fun adopt(tmpPath: String, name: String): String = withPlatformLock(lock) {
        val bytes = readFileBytes(tmpPath) ?: error("can't save the file")
        val uri = freeUri(name)
        writeFileBytes(uri, bytes)
        deleteFileIfExists(tmpPath)
        uri
    }

    /** Every file saved in the virtual downloads folder. */
    internal fun list(): List<FolderFile> =
        WebIndexedDb.listDirSync("$WEB_FILES_DIR/$SUBDIR")
            .filterNot { (name, _) -> name.startsWith(".") }
            .map { (name, bytes) -> FolderFile("$SUBDIR/$name", name, bytes.size.toLong()) }

    /** Triggers a browser download via a Blob URL and temporary `<a download>` element. */
    fun triggerDownload(fileName: String, mime: String, bytes: ByteArray) {
        runCatching { jsTriggerBlobDownload(fileName, mime, bytes.toJsUint8Array()) }
    }

    private fun freeUri(name: String): String {
        val stem = name.substringBeforeLast('.')
        val ext = name.substringAfterLast('.', "").let { if (it.isEmpty()) "" else ".$it" }
        return generateSequence(0) { it + 1 }
            .map { n -> "$SUBDIR/" + if (n == 0) name else "$stem ($n)$ext" }
            .first { !fileExists(it) }
    }
}

@Suppress("UnusedParameter")
private fun jsTriggerBlobDownload(fileName: String, mime: String, bytes: JsAny): Unit = js(
    """
    {
      if (typeof document !== 'undefined' && typeof Blob !== 'undefined' && typeof URL !== 'undefined') {
        const blob = new Blob([bytes], { type: mime || 'application/octet-stream' });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = fileName;
        a.style.display = 'none';
        document.body.appendChild(a);
        a.click();
        document.body.removeChild(a);
        setTimeout(() => URL.revokeObjectURL(url), 10000);
      }
    }
    """,
)
