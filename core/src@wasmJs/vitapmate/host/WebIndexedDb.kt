@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.host

import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.js.ExperimentalWasmJsInterop
import kotlin.js.JsAny
import kotlinx.coroutines.suspendCancellableCoroutine
import vitapmate.observability.Log

internal const val WEB_FILES_DIR = "/files"
internal const val WEB_CACHE_DIR = "/cache"

/** Normalizes virtual web paths, resolving relative paths under [WEB_FILES_DIR]. */
internal fun normalizeWebPath(path: String): String {
    val raw = if (path.startsWith("/")) path else "$WEB_FILES_DIR/$path"
    val parts = ArrayList<String>()
    for (segment in raw.split('/')) {
        when (segment) {
            "", "." -> Unit
            ".." -> if (parts.isNotEmpty()) parts.removeAt(parts.lastIndex)
            else -> parts.add(segment)
        }
    }
    return "/" + parts.joinToString("/")
}

/** Exception wrapping a rejected JavaScript Promise with its JS error name and message. */
internal class JsBridgeException(
    val jsName: String,
    override val message: String,
) : Exception("$jsName: $message")

internal suspend fun awaitJsPromise(promise: JsAny): JsAny? = suspendCancellableCoroutine { cont ->
    jsPromiseThen(
        promise,
        onResolve = { value -> if (cont.isActive) cont.resume(value) },
        onReject = { err ->
            if (cont.isActive) {
                cont.resumeWithException(JsBridgeException(jsErrorName(err), jsErrorMessage(err)))
            }
        },
    )
}

internal fun ByteArray.toJsUint8Array(): JsAny {
    val out = jsNewUint8Array(size)
    for (i in indices) {
        jsUint8ArraySet(out, i, this[i].toInt() and 0xFF)
    }
    return out
}

internal fun jsUint8ArrayToByteArray(arr: JsAny): ByteArray {
    val len = jsUint8ArrayLength(arr)
    val out = ByteArray(len)
    for (i in 0 until len) {
        out[i] = jsUint8ArrayGet(arr, i).toByte()
    }
    return out
}

internal fun jsArrayBufferToByteArray(buf: JsAny): ByteArray =
    jsUint8ArrayToByteArray(jsArrayBufferToUint8Array(buf))

/**
 * Browser virtual filesystem backed by IndexedDB (`vitapmate-fs`, store `files`) with a synchronous
 * in-memory mirror so `readFileBytes` / `writeFileBytes` / `deleteFileIfExists` / `Docs` work
 * without blocking the JS event loop. Writes update memory immediately and flush asynchronously
 * in FIFO IndexedDB transaction order.
 */
object WebIndexedDb {
    private const val DB_NAME = "vitapmate-fs"
    private const val STORE_NAME = "files"

    private val memory = LinkedHashMap<String, ByteArray>()
    private var db: JsAny? = null
    private var initialized = false

    /** Opens IndexedDB and hydrates the in-memory mirror. Safe to call more than once. */
    suspend fun init() {
        if (initialized) return
        initialized = true
        val opened = try {
            awaitJsPromise(jsOpenIdb(DB_NAME, STORE_NAME))
        } catch (e: Throwable) {
            Log.warn("web.idb", "indexedDB unavailable; using memory-only fs: ${e::class.simpleName}")
            null
        }
        db = opened
        if (opened != null) {
            runCatching { loadAll() }
                .onSuccess { entries ->
                    for ((path, bytes) in entries) {
                        memory[normalizeWebPath(path)] = bytes
                    }
                }
                .onFailure { e ->
                    Log.warn("web.idb", "hydrate failed: ${e::class.simpleName}")
                }
        }
    }

    /** Loads every stored `(path, bytes)` entry from IndexedDB (or the memory mirror if unavailable). */
    suspend fun loadAll(): List<Pair<String, ByteArray>> {
        val opened = ensureDb() ?: return snapshotAll()
        val raw = awaitJsPromise(jsIdbLoadAll(opened, STORE_NAME)) ?: return emptyList()
        val count = jsArrayLength(raw)
        val out = ArrayList<Pair<String, ByteArray>>(count)
        for (i in 0 until count) {
            val entry = jsArrayGet(raw, i) ?: continue
            val key = jsEntryKey(entry)
            val bytes = jsUint8ArrayToByteArray(jsEntryValue(entry))
            out.add(key to bytes)
        }
        return out
    }

    /** Writes [bytes] at [path] in both the memory mirror and IndexedDB. */
    suspend fun put(path: String, bytes: ByteArray) {
        val norm = normalizeWebPath(path)
        val copy = bytes.copyOf()
        memory[norm] = copy
        val opened = ensureDb() ?: return
        awaitJsPromise(jsIdbPut(opened, STORE_NAME, norm, copy.toJsUint8Array()))
    }

    /** Deletes [path] from both the memory mirror and IndexedDB. */
    suspend fun delete(path: String) {
        val norm = normalizeWebPath(path)
        memory.remove(norm)
        val opened = ensureDb() ?: return
        awaitJsPromise(jsIdbDelete(opened, STORE_NAME, norm))
    }

    /** Deletes every entry at or beneath [prefix] from both memory and IndexedDB. */
    suspend fun deletePrefix(prefix: String) {
        val matching = removePrefixFromMemory(prefix)
        if (matching.isEmpty()) return
        val opened = ensureDb() ?: return
        awaitJsPromise(jsIdbDeleteKeys(opened, STORE_NAME, toJsStringArray(matching)))
    }

    /** Clears all stored files from both memory and IndexedDB. */
    suspend fun clear() {
        memory.clear()
        val opened = ensureDb() ?: return
        awaitJsPromise(jsIdbClear(opened, STORE_NAME))
    }

    /** Synchronous read from the hydrated memory mirror. */
    fun readSync(path: String): ByteArray? = memory[normalizeWebPath(path)]?.copyOf()

    /** Synchronous existence check against the hydrated memory mirror. */
    fun existsSync(path: String): Boolean = normalizeWebPath(path) in memory

    /** Synchronous write into the memory mirror with FIFO write-behind to IndexedDB. */
    fun writeSync(path: String, bytes: ByteArray) {
        val norm = normalizeWebPath(path)
        val copy = bytes.copyOf()
        memory[norm] = copy
        val opened = db ?: return
        jsIgnoreRejection(jsIdbPut(opened, STORE_NAME, norm, copy.toJsUint8Array())) { reason ->
            Log.warn("web.idb", "async put failed: $reason")
        }
    }

    /** Synchronous delete from the memory mirror with FIFO write-behind to IndexedDB. */
    fun deleteSync(path: String): Boolean {
        val norm = normalizeWebPath(path)
        val removed = memory.remove(norm) != null
        val opened = db
        if (removed && opened != null) {
            jsIgnoreRejection(jsIdbDelete(opened, STORE_NAME, norm)) { reason ->
                Log.warn("web.idb", "async delete failed: $reason")
            }
        }
        return removed
    }

    /** Synchronous prefix delete from the memory mirror with FIFO write-behind to IndexedDB. */
    fun deletePrefixSync(prefix: String) {
        val matching = removePrefixFromMemory(prefix)
        val opened = db ?: return
        if (matching.isEmpty()) return
        jsIgnoreRejection(jsIdbDeleteKeys(opened, STORE_NAME, toJsStringArray(matching))) { reason ->
            Log.warn("web.idb", "async prefix delete failed: $reason")
        }
    }

    /** Lists direct child `(fileName, bytes)` entries under [dir]. */
    fun listDirSync(dir: String): List<Pair<String, ByteArray>> {
        val base = normalizeWebPath(dir).trimEnd('/')
        val prefix = "$base/"
        return memory.entries.mapNotNull { (path, bytes) ->
            if (!path.startsWith(prefix)) return@mapNotNull null
            val rest = path.removePrefix(prefix)
            if (rest.isEmpty() || '/' in rest) return@mapNotNull null
            rest to bytes.copyOf()
        }
    }

    /** Snapshot of every `(path, bytes)` currently in memory. */
    fun snapshotAll(): List<Pair<String, ByteArray>> = memory.entries.map { (k, v) -> k to v.copyOf() }

    private fun removePrefixFromMemory(prefix: String): List<String> {
        val norm = normalizeWebPath(prefix).trimEnd('/')
        val slashPrefix = "$norm/"
        val matching = memory.keys.filter { it == norm || it.startsWith(slashPrefix) }
        matching.forEach(memory::remove)
        return matching
    }

    private fun toJsStringArray(items: List<String>): JsAny {
        val arr = jsNewStringArray()
        for (item in items) {
            jsPushString(arr, item)
        }
        return arr
    }

    private suspend fun ensureDb(): JsAny? {
        if (!initialized) init()
        return db
    }
}

@Suppress("UnusedParameter")
internal fun jsPromiseThen(promise: JsAny, onResolve: (JsAny?) -> Unit, onReject: (JsAny?) -> Unit): Unit =
    js("promise.then(onResolve, onReject)")

@Suppress("UnusedParameter")
internal fun jsErrorName(err: JsAny?): String =
    js("(err && typeof err === 'object' && typeof err.name === 'string') ? err.name : 'Error'")

@Suppress("UnusedParameter")
internal fun jsErrorMessage(err: JsAny?): String =
    js("(err && typeof err === 'object' && typeof err.message === 'string') ? err.message : String(err ?? '')")

@Suppress("UnusedParameter")
private fun jsNewUint8Array(length: Int): JsAny = js("new Uint8Array(length)")

@Suppress("UnusedParameter")
private fun jsUint8ArrayLength(arr: JsAny): Int = js("arr.byteLength | 0")

@Suppress("UnusedParameter")
private fun jsUint8ArrayGet(arr: JsAny, index: Int): Int = js("arr[index] & 0xff")

@Suppress("UnusedParameter")
private fun jsUint8ArraySet(arr: JsAny, index: Int, value: Int): Unit =
    js("{ arr[index] = value & 0xff; }")

@Suppress("UnusedParameter")
private fun jsArrayBufferToUint8Array(buf: JsAny): JsAny = js("new Uint8Array(buf)")

@Suppress("UnusedParameter")
internal fun jsArrayLength(arr: JsAny): Int = js("arr.length | 0")

@Suppress("UnusedParameter")
internal fun jsArrayGet(arr: JsAny, index: Int): JsAny? = js("arr[index]")

private fun jsNewStringArray(): JsAny = js("[]")

@Suppress("UnusedParameter")
private fun jsPushString(arr: JsAny, value: String): Unit =
    js("{ arr.push(value); }")

@Suppress("UnusedParameter")
private fun jsEntryKey(entry: JsAny): String = js("entry.key")

@Suppress("UnusedParameter")
private fun jsEntryValue(entry: JsAny): JsAny = js("entry.value")

@Suppress("UnusedParameter")
private fun jsIgnoreRejection(promise: JsAny, onError: (String) -> Unit): Unit =
    js("{ promise.catch(e => onError(String(e))); }")

@Suppress("UnusedParameter")
private fun jsOpenIdb(dbName: String, storeName: String): JsAny = js(
    """
    new Promise((resolve, reject) => {
      if (typeof indexedDB === 'undefined') {
        reject(new Error('indexedDB unavailable'));
        return;
      }
      const req = indexedDB.open(dbName, 1);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(storeName)) {
          db.createObjectStore(storeName);
        }
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error || new Error('indexedDB open failed'));
    })
    """,
)

@Suppress("UnusedParameter")
private fun jsIdbLoadAll(db: JsAny, storeName: String): JsAny = js(
    """
    new Promise((resolve, reject) => {
      const tx = db.transaction(storeName, 'readonly');
      const store = tx.objectStore(storeName);
      const out = [];
      const req = store.openCursor();
      req.onsuccess = () => {
        const cursor = req.result;
        if (!cursor) {
          resolve(out);
          return;
        }
        const raw = cursor.value;
        const bytes = raw instanceof Uint8Array
          ? raw
          : (raw instanceof ArrayBuffer ? new Uint8Array(raw) : new Uint8Array(0));
        out.push({ key: String(cursor.key), value: bytes });
        cursor.continue();
      };
      req.onerror = () => reject(req.error || new Error('indexedDB cursor failed'));
    })
    """,
)

@Suppress("UnusedParameter")
private fun jsIdbPut(db: JsAny, storeName: String, key: String, value: JsAny): JsAny = js(
    """
    new Promise((resolve, reject) => {
      const tx = db.transaction(storeName, 'readwrite');
      tx.objectStore(storeName).put(value, key);
      tx.oncomplete = () => resolve(null);
      tx.onerror = () => reject(tx.error || new Error('indexedDB put failed'));
      tx.onabort = () => reject(tx.error || new Error('indexedDB put aborted'));
    })
    """,
)

@Suppress("UnusedParameter")
private fun jsIdbDelete(db: JsAny, storeName: String, key: String): JsAny = js(
    """
    new Promise((resolve, reject) => {
      const tx = db.transaction(storeName, 'readwrite');
      tx.objectStore(storeName).delete(key);
      tx.oncomplete = () => resolve(null);
      tx.onerror = () => reject(tx.error || new Error('indexedDB delete failed'));
      tx.onabort = () => reject(tx.error || new Error('indexedDB delete aborted'));
    })
    """,
)

@Suppress("UnusedParameter")
private fun jsIdbDeleteKeys(db: JsAny, storeName: String, keys: JsAny): JsAny = js(
    """
    new Promise((resolve, reject) => {
      const tx = db.transaction(storeName, 'readwrite');
      const store = tx.objectStore(storeName);
      for (let i = 0; i < keys.length; i++) {
        store.delete(keys[i]);
      }
      tx.oncomplete = () => resolve(null);
      tx.onerror = () => reject(tx.error || new Error('indexedDB batch delete failed'));
      tx.onabort = () => reject(tx.error || new Error('indexedDB batch delete aborted'));
    })
    """,
)

@Suppress("UnusedParameter")
private fun jsIdbClear(db: JsAny, storeName: String): JsAny = js(
    """
    new Promise((resolve, reject) => {
      const tx = db.transaction(storeName, 'readwrite');
      tx.objectStore(storeName).clear();
      tx.oncomplete = () => resolve(null);
      tx.onerror = () => reject(tx.error || new Error('indexedDB clear failed'));
      tx.onabort = () => reject(tx.error || new Error('indexedDB clear aborted'));
    })
    """,
)
