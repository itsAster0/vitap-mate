package vitapmate.data

import androidx.compose.runtime.mutableStateOf
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.core.DocAction
import vitapmate.core.DocSort
import vitapmate.core.FileLink
import vitapmate.core.FolderFile
import vitapmate.core.MessTable
import vitapmate.core.activeMessMenu
import vitapmate.core.docKindOf
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.platform.AtomicRef
import vitapmate.platform.isMainThread
import vitapmate.platform.nowMs

/**
 * The app's view of the files it saved for the student (VTOP downloads, outing passes, imported
 * files): each lives only in the download folder ([Downloads]); Rust owns `files/docs/index.json`
 * and every mutation on it, while Kotlin owns file I/O and calls Rust after each write or delete.
 * Log src `docs`: counts, sizes and kinds only, never file names.
 */
expect object Docs : DocLibrary

/** What [Docs] does on both platforms; the abstract members are the files themselves. */
abstract class DocLibrary internal constructor() {
    private val sortState = mutableStateOf(DocSort.RECENTLY_OPENED)
    private val lock = Mutex()
    internal val scope = CoroutineScope(
        SupervisorJob() + Dispatchers.IO + CoroutineExceptionHandler { _, e -> Log.warn("docs", "uncaught: ${e::class.simpleName}", fields = mapOf("error" to e.toString().take(200))) },
    )
    private val ready = CompletableDeferred<Unit>()
    private val readState = mutableStateOf(false)
    private val savedUriById = mutableMapOf<String, String>()
    private var counter = 0

    val docs: List<Doc> get() = AppStore.view.docs

    private val currentDocs: List<Doc> get() = AppStore.flow.value.docs

    val isLoaded: Boolean get() = readState.value

    suspend fun loaded(): List<Doc> {
        ready.await()
        return currentDocs
    }

    suspend fun messMenu(): Doc? = activeMessMenu(loaded())

    /** A sort picked but not yet written; it wins over the index's when picked before that is read. */
    private val pickedSort = AtomicRef<DocSort?>(null)

    /**
     * The library's sort, kept in Rust's index. A pick shows at once; the write that follows saves
     * the latest pick, so quick picks land in the order they were made.
     */
    var sort: DocSort
        get() = sortState.value
        set(value) {
            pickedSort.set(value)
            if (isMainThread()) sortState.value = value else AppScope.launch { sortState.value = value }
            scope.launch {
                ready.await()
                lock.withLock {
                    // Null: a later pick's write already saved it.
                    val latest = pickedSort.getAndSet(null) ?: return@withLock
                    withContext(Dispatchers.Main) { sortState.value = latest }
                    flow("docs.sort") { f -> AppCore.await().docAction(f, DocAction.SetSort(latest)) }
                }
            }
        }

    /** Waits for the settings and [AppCore], then shows the saved sort. */
    internal suspend fun load(loadSettings: () -> Unit) {
        try {
            loadSettings()
            lock.withLock {
                attempt {
                    flow("docs.init") { f ->
                        val core = AppCore.await()
                        AppStore.awaitSync()
                        val savedSort = core.docsSort(f)
                        val picked = pickedSort.getAndSet(null)
                        val activeSort = picked ?: savedSort
                        if (picked != null) core.docAction(f, DocAction.SetSort(picked))
                        withContext(Dispatchers.Main) { sortState.value = activeSort }
                    }
                }.onFailure { Log.error("docs", "index unreadable: ${it::class.simpleName}") }
            }
        } finally {
            ready.complete(Unit)
            withContext(Dispatchers.Main) { readState.value = true }
        }
    }

    fun byId(id: String): Doc? =
        (if (isMainThread()) docs else currentDocs).firstOrNull { it.id == id }

    abstract fun mimeOf(fileName: String, fallback: String? = null): String

    internal abstract fun extensionOf(mime: String): String?

    abstract fun exists(doc: Doc): Boolean

    abstract fun readBytes(doc: Doc): ByteArray

    /** [doc]'s file for [vitapmate.platform.PlatformActions] to open or share; null while it is still being moved to the download folder. */
    abstract fun pathOf(doc: Doc): String?

    internal abstract suspend fun deleteFile(uri: String)

    /** Every file in the download folder, or null when it can't be read. Off the main thread. */
    internal abstract fun listFiles(): List<FolderFile>?

    /**
     * The one save for fetched files: [bytes] as [name] (an extension from [mime] is added when
     * the name has none) into the download folder ([Downloads], which asks for one the first
     * time) and Docs, with its [source] ("vtop", "coursepage", "outing", ...). An [id] saved
     * before is replaced.
     */
    abstract suspend fun save(name: String, mime: String?, bytes: ByteArray, source: String, id: String? = null, flow: String? = null): Doc

    /** The saved document [id], while its file is still there. */
    internal suspend fun kept(id: String): Doc? {
        ready.await()
        return currentDocs.firstOrNull { it.id == id }?.takeIf { withContext(Dispatchers.IO) { exists(it) } }
    }

    /**
     * The document [id] from Docs when [reuse] and its file is still there (second: true), else
     * downloaded straight from VTOP (whatever the connection setting) from the [link] Rust signs,
     * and saved as [id] under VTOP's name. Finishes even if the caller's screen goes.
     */
    abstract suspend fun download(id: String, source: String, flow: String, reuse: Boolean, link: suspend () -> FileLink): Pair<Doc, Boolean>

    suspend fun rename(id: String, name: String) = act("docs.rename", DocAction.Rename(id, name))

    suspend fun setMessMenu(id: String, on: Boolean) = act("docs.mess_menu", DocAction.SetMessMenu(id, on))

    suspend fun useAsMessMenu(id: String, tables: List<MessTable>?, sheet: String?) =
        act("docs.mess_menu", DocAction.UseMessMenu(id, tables, sheet))

    // Bookkeeping only: a failure is logged, never shown or thrown into the screen.
    suspend fun opened(id: String) {
        attempt { act("docs.opened", DocAction.Opened(id, nowMs())) }.onFailure { Log.warn("docs", "opened not saved: ${it::class.simpleName}") }
    }

    suspend fun saveView(id: String, page: Int, zoom: Float) {
        attempt { act("docs.view", DocAction.SaveView(id, page, zoom.toDouble())) }.onFailure { Log.warn("docs", "view not saved: ${it::class.simpleName}") }
    }

    suspend fun remove(id: String) {
        ready.await()
        lock.withLock {
            val doc = currentDocs.firstOrNull { it.id == id }
            val uri = doc?.uri ?: savedUriById.remove(id)
            savedUriById.remove(id)
            if (doc == null && uri == null) return@withLock
            uri?.let { deleteFile(it) }
            flow("docs.remove") { f ->
                val core = AppCore.await()
                withContext(Dispatchers.IO) { core.docAction(f, DocAction.Remove(id)) }
            }
        }
    }

    internal fun fileNameOf(name: String, mime: String?): String {
        val clean = name.substringAfterLast('/').substringAfterLast('\\').trim()
        val ext = clean.substringAfterLast('.', "").lowercase().takeIf { it.isNotEmpty() && it.length <= 5 }
            ?: mime?.let { extensionOf(it) }
        val base = clean.substringBeforeLast('.').ifEmpty { clean }.replace(Regex("""[\\/:*?"<>|\u0000-\u001f]"""), "_").take(120).ifEmpty { "document" }
        return base + (ext?.let { ".$it" } ?: "")
    }

    internal suspend fun register(uri: String, fileName: String, size: Long, source: String, id: String?, flow: String?): Doc {
        ready.await()
        return lock.withLock {
            // Saving an [id] again replaces it (a re-download); [kept] finds the copy to reuse.
            // Check [savedUriById] too in case a second save for [id] lands before ShellHub pushes the first.
            val previousUri = currentDocs.firstOrNull { id != null && it.id == id }?.uri ?: id?.let(savedUriById::get)
            previousUri?.takeIf { it != uri }?.let { deleteFile(it) }
            if (id != null) savedUriById[id] = uri
            val doc = Doc(
                id ?: "doc-${nowMs()}-${counter++}",
                fileName.substringBeforeLast('.').ifEmpty { fileName },
                fileName,
                uri,
                docKindOf(fileName),
                size,
                source,
                nowMs(),
                lastOpenedAt = null,
                asMessMenu = false,
                page = 0,
                zoom = 1.0,
            )
            val core = AppCore.await()
            withContext(Dispatchers.IO) { core.docAction(flow ?: "docs.save", DocAction.Add(doc)) }
            Log.info("docs", "saved", flow, mapOf("kind" to doc.kind.name, "bytes" to "${doc.size}", "source" to source, "count" to "${currentDocs.size}"))
            doc
        }
    }

    /**
     * Catches up with what the student did in the download folder outside the app (Docs opened):
     * lists its files and lets Rust reconcile removed, renamed and newly added files.
     */
    suspend fun refresh() {
        attempt { reconcile() }.onFailure { Log.warn("docs", "refresh failed: ${it::class.simpleName}") }
    }

    private suspend fun reconcile() {
        ready.await()
        val files = withContext(Dispatchers.IO) { listFiles() } ?: return
        lock.withLock {
            flow("docs.refresh") { f ->
                val core = AppCore.await()
                val res = withContext(Dispatchers.IO) { core.docsReconcile(f, files, nowMs()) }
                if (!res.changed) return@flow
                Log.info("docs", "folder caught up", f, mapOf("removed" to "${res.removed}", "renamed" to "${res.renamed}", "added" to "${res.added}", "count" to "${res.docs.size}"))
            }
        }
    }

    internal suspend fun act(flowName: String, action: DocAction) {
        ready.await()
        lock.withLock {
            flow(flowName) { f ->
                val core = AppCore.await()
                withContext(Dispatchers.IO) { core.docAction(f, action) }
            }
        }
    }
}
