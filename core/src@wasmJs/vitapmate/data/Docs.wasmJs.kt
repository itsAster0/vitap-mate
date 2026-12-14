package vitapmate.data

import vitapmate.platform.IoDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.core.FileLink
import vitapmate.core.FolderFile
import vitapmate.core.Header
import vitapmate.core.HttpRequest
import vitapmate.host.WebNetPort
import vitapmate.platform.cacheDir
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.fileExists
import vitapmate.platform.filesDir
import vitapmate.platform.nowMs
import vitapmate.platform.readFileBytes

actual object Docs : DocLibrary() {
    private var tmpCounter = 0

    /** Starts loading the index from Rust. Called once, by [AppCore]. */
    internal fun init() {
        scope.launch { load { Settings.load(filesDir) } }
    }

    override fun mimeOf(fileName: String, fallback: String?): String {
        val ext = fileName.substringAfterLast('.', "").lowercase()
        return EXT_TO_MIME[ext] ?: fallback ?: "application/octet-stream"
    }

    override fun extensionOf(mime: String): String? {
        val clean = mime.substringBefore(';').trim().lowercase()
        return MIME_TO_EXT[clean]
    }

    override fun exists(doc: Doc): Boolean = doc.uri?.let(::fileExists) == true

    override fun readBytes(doc: Doc): ByteArray =
        doc.uri?.let(::readFileBytes) ?: error("can't open the file")

    override fun pathOf(doc: Doc): String? = doc.uri

    override suspend fun deleteFile(uri: String) {
        withContext(IoDispatcher) { deleteFileIfExists(uri) }
    }

    override fun listFiles(): List<FolderFile>? = Downloads.list()

    override suspend fun save(
        name: String,
        mime: String?,
        bytes: ByteArray,
        source: String,
        id: String?,
        flow: String?,
    ): Doc {
        val uri = withContext(IoDispatcher) { Downloads.save(fileNameOf(name, mime), bytes) }
        return register(uri, uri.substringAfterLast('/'), bytes.size.toLong(), source, id, flow)
    }

    override suspend fun download(
        id: String,
        source: String,
        flow: String,
        reuse: Boolean,
        link: suspend () -> FileLink,
    ): Pair<Doc, Boolean> {
        if (reuse) kept(id)?.let { return it to true }
        val l = link()
        AppCore.await()
        val net = checkNotNull(AppCore.net)
        return scope.async {
            val (uri, size) = fetch(net, l)
            register(uri, uri.substringAfterLast('/'), size, source, id, flow)
        }.await() to false
    }

    /** Downloads [link] through [WebNetPort] (rewriting VTOP URLs through the proxy when needed). */
    internal suspend fun fetch(net: WebNetPort, link: FileLink): Pair<String, Long> {
        val tmp = "$cacheDir/tmp-dl-${nowMs()}-${tmpCounter++}"
        try {
            val url = net.proxiedUrl(link.url)
            val answer = net.httpSend(
                HttpRequest(
                    method = "GET",
                    url = url,
                    headers = listOf(Header("Cookie", link.cookie)),
                    body = ByteArray(0),
                    timeoutMs = 0u,
                    connectTimeoutMs = 0u,
                    downloadTo = tmp,
                ),
            )
            check(answer.status.toInt() == 200) { "Download failed" }
            val uri = Downloads.adopt(tmp, fileNameOf(link.name, link.mime))
            return uri to (answer.savedSize ?: 0uL).toLong()
        } finally {
            deleteFileIfExists(tmp)
        }
    }

    private val EXT_TO_MIME = mapOf(
        "pdf" to "application/pdf",
        "png" to "image/png",
        "jpg" to "image/jpeg",
        "jpeg" to "image/jpeg",
        "webp" to "image/webp",
        "gif" to "image/gif",
        "svg" to "image/svg+xml",
        "txt" to "text/plain",
        "csv" to "text/csv",
        "json" to "application/json",
        "jsonl" to "application/x-ndjson",
        "html" to "text/html",
        "htm" to "text/html",
        "xlsx" to "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xls" to "application/vnd.ms-excel",
        "docx" to "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "doc" to "application/msword",
        "pptx" to "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "ppt" to "application/vnd.ms-powerpoint",
        "zip" to "application/zip",
    )

    private val MIME_TO_EXT = mapOf(
        "application/pdf" to "pdf",
        "image/png" to "png",
        "image/jpeg" to "jpg",
        "image/webp" to "webp",
        "image/gif" to "gif",
        "image/svg+xml" to "svg",
        "text/plain" to "txt",
        "text/csv" to "csv",
        "application/json" to "json",
        "application/x-ndjson" to "jsonl",
        "text/html" to "html",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" to "xlsx",
        "application/vnd.ms-excel" to "xls",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" to "docx",
        "application/msword" to "doc",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" to "pptx",
        "application/vnd.ms-powerpoint" to "ppt",
        "application/zip" to "zip",
    )
}
