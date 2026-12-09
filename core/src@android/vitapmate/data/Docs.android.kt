package vitapmate.data

import android.app.DownloadManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import java.io.File
import java.io.InputStream
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.Doc
import vitapmate.core.DocAction
import vitapmate.core.FileLink
import vitapmate.core.FolderFile
import vitapmate.observability.Log
import vitapmate.observability.flow

actual object Docs : DocLibrary() {
    /** Safety re-check interval in case an OEM removes a cancelled download without broadcasting. */
    private const val DOWNLOAD_RECHECK_MS = 30_000L

    private var app: Context? = null

    private val ctx: Context get() = checkNotNull(app) { "Docs.init not called" }

    /**
     * Starts loading the index from Rust off the main thread and resumes VTOP downloads still
     * to copy; later calls do nothing.
     */
    @Synchronized
    fun init(context: Context) {
        if (app != null) return
        val ctx = context.applicationContext
        Downloads.init(ctx)
        // Docs follow their files when the student picks another folder.
        Downloads.onMoved = { moves -> scope.launch { act("docs.remap", DocAction.Remap(moves)) } }
        app = ctx
        scope.launch {
            load { Settings.load(ctx) }
            attempt {
                val pending = flow("docs.resume") { f -> AppCore.await().docsDownloadsPending(f) }
                pending.forEach { watch(ctx, it.id, it.name, it.source) }
            }
        }
    }

    /** Where [doc]'s file is; null while still being migrated from app storage. */
    fun uriOf(doc: Doc): Uri? = doc.uri?.let(Uri::parse)

    /**
     * [doc]'s content URI in the download folder, shared as is; a plain file (Android 9 and older,
     * when the public Downloads wasn't writable) goes through the app's FileProvider instead.
     * Null while the document is still being moved there from app storage.
     */
    fun shareableUriOf(context: Context, doc: Doc): Uri? = uriOf(doc)?.let { uri ->
        val path = uri.path
        if (uri.scheme == "file" && path != null) FileProvider.getUriForFile(context, "${context.packageName}.logs", File(path)) else uri
    }

    override fun pathOf(doc: Doc): String? = shareableUriOf(ctx, doc)?.toString()

    override fun mimeOf(fileName: String, fallback: String?): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(fileName.substringAfterLast('.', "").lowercase()) ?: fallback ?: "application/octet-stream"

    override fun extensionOf(mime: String): String? = MimeTypeMap.getSingleton().getExtensionFromMimeType(mime)

    override suspend fun deleteFile(uri: String) = Downloads.delete(Uri.parse(uri))

    override fun listFiles(): List<FolderFile>? = Downloads.list()

    private fun fileOf(doc: Doc): Uri = uriOf(doc) ?: error("not in the download folder yet")

    override fun exists(doc: Doc): Boolean = uriOf(doc)?.let(Downloads::exists) == true

    fun open(doc: Doc): ParcelFileDescriptor =
        ctx.contentResolver.openFileDescriptor(fileOf(doc), "r") ?: error("can't open the file")

    override fun readBytes(doc: Doc): ByteArray = (ctx.contentResolver.openInputStream(fileOf(doc)) ?: error("can't open the file")).use { it.readBytes() }

    /**
     * Runs [block] on a temporary copy of [doc] in the cache, for APIs that need a [File] (a zip
     * reader); the copy is deleted after.
     */
    fun <T> withFile(doc: Doc, block: (File) -> T): T {
        val tmp = File(File(ctx.cacheDir, "docs").apply { mkdirs() }, "${System.nanoTime()}-${doc.file.substringAfterLast('/')}")
        try {
            (ctx.contentResolver.openInputStream(fileOf(doc)) ?: error("can't open the file")).use { input -> tmp.outputStream().use(input::copyTo) }
            return block(tmp)
        } finally {
            tmp.delete()
        }
    }

    override suspend fun save(name: String, mime: String?, bytes: ByteArray, source: String, id: String?, flow: String?): Doc =
        add(name, mime, source, id, flow, bytes.size.toLong()) { bytes.inputStream() }

    suspend fun save(name: String, mime: String?, file: File, source: String, id: String? = null, flow: String? = null): Doc =
        add(name, mime, source, id, flow, file.length()) { file.inputStream() }

    suspend fun import(context: Context, uri: Uri, flow: String? = null): Doc {
        val resolver = context.contentResolver
        val (display, mime) = withContext(Dispatchers.IO) {
            val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
                ?: "Document"
            name to resolver.getType(uri)
        }
        val fileName = fileNameOf(display, mime)
        val (dest, size) = Downloads.saveStream(fileName, mimeOf(fileName, mime), flow) {
            resolver.openInputStream(uri) ?: error("can't read the file")
        }
        return register(dest.toString(), fileName, size, "import", null, flow)
    }

    class Staged(val name: String, val mime: String?, val file: File)

    suspend fun stage(context: Context, uri: Uri): Staged = withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val display = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
            ?: uri.lastPathSegment ?: "Document"
        val mime = resolver.getType(uri)
        val name = fileNameOf(display, mime)
        val file = File(File(context.cacheDir, "docs").apply { mkdirs() }, "${System.nanoTime()}-$name")
        try {
            (resolver.openInputStream(uri) ?: error("can't read the file")).use { input -> file.outputStream().use(input::copyTo) }
        } catch (e: Throwable) {
            file.delete()
            throw e
        }
        Staged(name, mime, file)
    }

    /**
     * The document [id] from Docs when [reuse] and its file is still there (second: true), else
     * [fetch]ed by Rust to a temporary file and saved as [id] named [name], replacing any old copy
     * so app-fetched files open offline later. The temporary file is deleted once saved.
     */
    suspend fun keep(id: String, source: String, flow: String, name: String, mime: String?, reuse: Boolean = true, fetch: suspend () -> File): Pair<Doc, Boolean> {
        if (reuse) kept(id)?.let { return it to true }
        val file = fetch()
        return try {
            save(name, mime, file, source, id, flow) to false
        } finally {
            withContext(Dispatchers.IO) { file.delete() }
        }
    }

    /**
     * Android's DownloadManager fetches the file, its progress in the system's notification. It
     * keeps the partial file in its own cache and its copy goes once saved, so a stopped download
     * leaves nothing in the app's storage.
     */
    override suspend fun download(id: String, source: String, flow: String, reuse: Boolean, link: suspend () -> FileLink): Pair<Doc, Boolean> =
        download(ctx, id, source, flow, reuse, link)

    suspend fun download(context: Context, id: String, source: String, flow: String, reuse: Boolean, link: suspend () -> FileLink): Pair<Doc, Boolean> {
        if (reuse) kept(id)?.let { return it to true }
        val l = link()
        val fileName = fileNameOf(l.name, l.mime)
        val mime = mimeOf(fileName, l.mime)
        val manager = context.getSystemService(DownloadManager::class.java)
        // Downloads/vitapmate: DownloadManager writes the file there itself (Android 10+). A chosen
        // folder is a SAF tree it can't write, so the file streams in from its cache once done.
        val direct = Build.VERSION.SDK_INT >= 29 && Downloads.target() == null
        val request = DownloadManager.Request(Uri.parse(l.url))
            .addRequestHeader("Cookie", l.cookie)
            .setTitle(fileName)
            .setMimeType(mime)
        if (direct) {
            request.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, "${Downloads.SUBDIR}/$fileName")
                .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
        } else {
            // Progress only: the finished file moves on, so a "completed" tap would find nothing.
            request.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE)
        }
        val downloadId = withContext(Dispatchers.IO) { manager.enqueue(request) }
        Log.info("docs", "download queued", flow, mapOf("source" to source, "direct" to "$direct"))
        return scope.async {
            val done = finished(context, manager, downloadId)
            if (direct) {
                // DownloadManager adds "-1" when the name is taken.
                val name = done.name.ifEmpty { fileName }
                val uri = Downloads.adopt(name, mime, manager.getUriForDownloadedFile(downloadId))
                register(uri.toString(), name, done.size, source, id, flow)
            } else {
                try {
                    val file = manager.getUriForDownloadedFile(downloadId) ?: error("no file")
                    add(fileName, mime, source, id, flow, done.size) { context.contentResolver.openInputStream(file) ?: error("can't read the file") }
                } finally {
                    manager.remove(downloadId)
                }
            }
        }.await() to false
    }

    private class Finished(val name: String, val size: Long)

    private fun queryDownload(manager: DownloadManager, downloadId: Long): Triple<Int, Int, Finished>? =
        manager.query(DownloadManager.Query().setFilterById(downloadId))?.use { c ->
            if (!c.moveToFirst()) return@use null
            fun text(column: String) = c.getString(c.getColumnIndexOrThrow(column)).orEmpty()
            Triple(
                c.getInt(c.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS)),
                c.getInt(c.getColumnIndexOrThrow(DownloadManager.COLUMN_REASON)),
                Finished(Uri.parse(text(DownloadManager.COLUMN_LOCAL_URI)).lastPathSegment.orEmpty(), c.getLong(c.getColumnIndexOrThrow(DownloadManager.COLUMN_TOTAL_SIZE_BYTES))),
            )
        }

    private suspend fun finished(context: Context, manager: DownloadManager, downloadId: Long): Finished {
        val appContext = context.applicationContext
        val signalRef = AtomicReference(CompletableDeferred<Unit>())
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(c: Context?, intent: Intent?) {
                if (intent?.getLongExtra(DownloadManager.EXTRA_DOWNLOAD_ID, -1L) == downloadId) {
                    signalRef.get().complete(Unit)
                }
            }
        }
        ContextCompat.registerReceiver(
            appContext,
            receiver,
            IntentFilter(DownloadManager.ACTION_DOWNLOAD_COMPLETE),
            ContextCompat.RECEIVER_EXPORTED,
        )
        try {
            while (true) {
                val next = CompletableDeferred<Unit>()
                signalRef.set(next)
                val row = withContext(Dispatchers.IO) { queryDownload(manager, downloadId) }
                when (row?.first) {
                    DownloadManager.STATUS_SUCCESSFUL -> return row.third
                    DownloadManager.STATUS_FAILED, null -> {
                        manager.remove(downloadId)
                        error(if (row?.first == DownloadManager.STATUS_FAILED) "Download failed" else "Download was cancelled")
                    }
                    else -> withTimeoutOrNull(DOWNLOAD_RECHECK_MS) { next.await() }
                }
            }
        } finally {
            runCatching { appContext.unregisterReceiver(receiver) }
        }
    }

    /**
     * Once DownloadManager download [downloadId] finishes, [save]s it as [name] from [source] (the
     * same name from the same source replaces the earlier one), then removes the DownloadManager
     * copy. Kept across launches until done.
     */
    fun watchDownload(context: Context, downloadId: Long, name: String, source: String) {
        scope.launch {
            flow("docs.download") { f -> AppCore.await().docAction(f, DocAction.DownloadStarted(downloadId, source, name)) }
            watch(context, downloadId, name, source)
        }
    }

    private fun watch(context: Context, downloadId: Long, name: String, source: String) {
        scope.launch {
            flow("docs.download") { f ->
                val manager = context.getSystemService(DownloadManager::class.java)
                attempt {
                    val done = finished(context, manager, downloadId)
                    val file = manager.getUriForDownloadedFile(downloadId) ?: error("no file")
                    add(name, null, source, "$source:$name", f, done.size) { context.contentResolver.openInputStream(file) ?: error("can't read the file") }
                    manager.remove(downloadId)
                }.onFailure { Log.warn("docs", "download failed: ${it::class.simpleName}", f) }
                AppCore.await().docAction(f, DocAction.DownloadFinished(downloadId))
            }
        }
    }

    private suspend fun add(name: String, mime: String?, source: String, id: String?, flow: String?, size: Long, open: () -> InputStream): Doc {
        val fileName = fileNameOf(name, mime)
        // Outside the lock: the first save may wait for the student to pick a folder.
        val (uri, written) = Downloads.saveStream(fileName, mimeOf(fileName, mime), flow, open)
        return register(uri.toString(), fileName, if (size > 0L) size else written, source, id, flow)
    }
}
