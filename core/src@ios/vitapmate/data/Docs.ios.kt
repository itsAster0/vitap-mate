package vitapmate.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUUID
import platform.UniformTypeIdentifiers.UTType
import vitapmate.core.Doc
import vitapmate.core.FileLink
import vitapmate.core.FolderFile
import vitapmate.core.Header
import vitapmate.core.HttpRequest
import vitapmate.host.IosNetPort
import vitapmate.platform.absolutePath
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.fileExists
import vitapmate.platform.filesDir
import vitapmate.platform.readFileBytes

actual object Docs : DocLibrary() {
    /** Starts loading the index from Rust off the main thread. Called once, by [AppCore]. */
    internal fun init() {
        scope.launch { load { Settings.load(filesDir) } }
    }

    override fun mimeOf(fileName: String, fallback: String?): String =
        UTType.typeWithFilenameExtension(fileName.substringAfterLast('.', "").lowercase())?.preferredMIMEType ?: fallback ?: "application/octet-stream"

    override fun extensionOf(mime: String): String? = UTType.typeWithMIMEType(mime)?.preferredFilenameExtension

    override fun exists(doc: Doc): Boolean = doc.uri?.let(::fileExists) == true

    override fun readBytes(doc: Doc): ByteArray = doc.uri?.let(::readFileBytes) ?: error("can't open the file")

    override fun pathOf(doc: Doc): String? = doc.uri?.let(::absolutePath)

    override suspend fun deleteFile(uri: String) {
        withContext(Dispatchers.IO) { deleteFileIfExists(uri) }
    }

    override fun listFiles(): List<FolderFile>? = Downloads.list()

    override suspend fun save(name: String, mime: String?, bytes: ByteArray, source: String, id: String?, flow: String?): Doc {
        val uri = withContext(Dispatchers.IO) { Downloads.save(fileNameOf(name, mime), bytes) }
        return register(uri, uri.substringAfterLast('/'), bytes.size.toLong(), source, id, flow)
    }

    override suspend fun download(id: String, source: String, flow: String, reuse: Boolean, link: suspend () -> FileLink): Pair<Doc, Boolean> {
        if (reuse) kept(id)?.let { return it to true }
        val l = link()
        AppCore.await()
        val net = checkNotNull(AppCore.net)
        return scope.async {
            val (uri, size) = fetch(net, l)
            register(uri, uri.substringAfterLast('/'), size, source, id, flow)
        }.await() to false
    }

    /** [link]'s file into the download folder, over the app's own NSURLSession: it knows VTOP's incomplete certificate chain. */
    internal suspend fun fetch(net: IosNetPort, link: FileLink): Pair<String, Long> {
        val tmp = NSTemporaryDirectory() + NSUUID().UUIDString
        try {
            val answer = net.httpSend(HttpRequest("GET", link.url, listOf(Header("Cookie", link.cookie)), ByteArray(0), timeoutMs = 0u, connectTimeoutMs = 0u, downloadTo = tmp))
            check(answer.status.toInt() == 200) { "Download failed" }
            return Downloads.adopt(tmp, fileNameOf(link.name, link.mime)) to (answer.savedSize ?: 0uL).toLong()
        } finally {
            deleteFileIfExists(tmp)
        }
    }
}
