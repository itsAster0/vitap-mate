@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.docs

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import kotlin.js.JsAny
import kotlinx.coroutines.launch
import org.jetbrains.skia.Image
import org.jetbrains.skia.Rect
import org.jetbrains.skia.Surface
import vitapmate.core.Doc
import vitapmate.core.MessTable
import vitapmate.data.Docs
import vitapmate.data.attempt
import vitapmate.data.messTables
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.showToast

private const val MAX_IMAGE_SIDE = 4096

/** The kinds of file Docs shows, for the browser's file picker. */
private const val DOC_TYPES = "application/pdf,image/*,text/*,.csv,.xls,.xlsx,.ods"

/** Files picked for the mess menu, by the token [rememberMessImportPicker] hands out. */
private val picked = mutableMapOf<String, WasmStagedMessFile>()
private var pickedCount = 0

/** The browser's back button belongs to the browser: the selection bar's own button ends a selection. */
@Composable
internal actual fun DocsBackHandler(enabled: Boolean, onBack: () -> Unit) = Unit

@Composable
internal actual fun rememberDocImportPicker(onImported: (Doc) -> Unit): () -> Unit {
    val scope = rememberCoroutineScope()
    val currentOnImported by rememberUpdatedState(onImported)
    return remember(scope) {
        {
            pickFile(DOC_TYPES) { name, mime, data ->
                scope.launch {
                    attempt {
                        flow("docs.import") { f ->
                            if (name == null) return@flow Log.info(SRC, "import cancelled", f)
                            val bytes = data?.toBytes() ?: error("can't read the file")
                            val doc = Docs.save(name, Docs.mimeOf(name, mime.ifEmpty { null }), bytes, "import", flow = f)
                            Log.info(SRC, "imported", f, mapOf("kind" to doc.kind.name, "bytes" to "${doc.size}", "count" to "${Docs.docs.size}"))
                            currentOnImported(doc)
                        }
                    }.onFailure { e ->
                        Log.warn(SRC, "import failed: ${e::class.simpleName}")
                        showToast("Couldn't add that file", "Please try another file.")
                    }
                }
            }
        }
    }
}

@Composable
internal actual fun rememberMessImportPicker(onPicked: (String) -> Unit): () -> Unit {
    val currentOnPicked by rememberUpdatedState(onPicked)
    return remember {
        {
            pickFile(DOC_TYPES) { name, _, data ->
                when {
                    name == null -> Unit
                    data == null -> showToast("Couldn't add that file", "Please try another file.")
                    else -> {
                        val token = "picked:${++pickedCount}"
                        picked[token] = WasmStagedMessFile(token, name, data.toBytes())
                        currentOnPicked(token)
                    }
                }
            }
        }
    }
}

@Composable
internal actual fun rememberStageMessFile(): suspend (String) -> StagedMessFile =
    remember { { token -> picked[token] ?: error("not a file") } }

/** The picked file's bytes, read when picked: the browser hands a page no path to come back to. */
private class WasmStagedMessFile(private val token: String, override val name: String, private val bytes: ByteArray) : StagedMessFile {
    // shortcut: like iOS, no spreadsheets until core's messTables reads bytes; read [bytes] then.
    override suspend fun readTables(): List<MessTable>? = null

    override suspend fun saveToDocs(flow: String): Doc = Docs.save(name, Docs.mimeOf(name), bytes, "import", flow = flow)

    override fun delete() {
        picked -= token
    }
}

/** A new tab, where the browser shows what it can; its downloads when the tab is blocked. */
@Composable
internal actual fun rememberDocExternalOpener(): (Doc) -> Unit = remember {
    { doc ->
        withFile(doc) { data, mime ->
            if (!openBlobInTab(data, mime)) shareOrDownload(filesOf(listOf(Triple(doc.file, mime, data))), doc.name, share = false)
        }
    }
}

@Composable
internal actual fun rememberSingleDocSharer(): (Doc) -> Unit = remember { { doc -> shareDocs(listOf(doc)) } }

@Composable
internal actual fun rememberMultiDocSharer(): (List<Doc>) -> Unit = remember { ::shareDocs }

/** The browser's share sheet where it takes files (most phones), else its downloads. */
private fun shareDocs(docs: List<Doc>) {
    val files = attempt { docs.map { Triple(it.file, Docs.mimeOf(it.file), Docs.readBytes(it).toBinaryString()) } }.getOrNull()
    if (files == null) return showMissing()
    shareOrDownload(filesOf(files), docs.singleOrNull()?.name ?: "${docs.size} documents", share = true)
}

private fun withFile(doc: Doc, block: (data: String, mime: String) -> Unit) {
    val data = attempt { Docs.readBytes(doc).toBinaryString() }.getOrNull() ?: return showMissing()
    block(data, Docs.mimeOf(doc.file))
}

private fun showMissing() = showToast("File missing", "It's no longer saved in this browser.")

internal actual fun canOpenDoc(doc: Doc): Boolean = Docs.exists(doc)

/** Skia decodes PNG, JPEG, WebP and GIF; a larger picture is drawn smaller so it fits a texture. */
internal actual fun loadDocImage(doc: Doc): ImageBitmap {
    val image = Image.makeFromEncoded(Docs.readBytes(doc))
    val side = maxOf(image.width, image.height)
    if (side <= MAX_IMAGE_SIDE) return image.toComposeImageBitmap()
    val scale = MAX_IMAGE_SIDE.toFloat() / side
    val width = (image.width * scale).toInt().coerceAtLeast(1)
    val height = (image.height * scale).toInt().coerceAtLeast(1)
    val surface = Surface.makeRasterN32Premul(width, height)
    surface.canvas.drawImageRect(image, Rect.makeWH(width.toFloat(), height.toFloat()))
    return surface.makeImageSnapshot().toComposeImageBitmap()
}

internal actual fun loadDocText(doc: Doc): String = Docs.readBytes(doc).decodeToString().take(1_000_000)

internal actual fun loadDocSpreadsheet(doc: Doc): Map<String, List<List<String>>> = messTables(doc).associate { it.name to it.rows }

/** One char per byte: the cheapest way to pass bytes across the JavaScript boundary without a library. */
private fun ByteArray.toBinaryString(): String = buildString(size) {
    for (byte in this@toBinaryString) append((byte.toInt() and 0xFF).toChar())
}

private fun String.toBytes(): ByteArray = ByteArray(length) { this[it].code.toByte() }

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun filesOf(files: List<Triple<String, String, String>>): JsAny =
    newArray().also { list -> files.forEach { (name, mime, data) -> pushFile(list, name, mime, data) } }

/**
 * Opens the browser's file picker for [accept]. [onPicked] gets the file's name (null when
 * cancelled), its type (may be empty), and its bytes as a binary string (null when unreadable).
 */
@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun pickFile(accept: String, onPicked: (String?, String, String?) -> Unit): Unit = js(
    """{
    var input = document.createElement('input');
    input.type = 'file';
    input.accept = accept;
    input.style.display = 'none';
    var settled = false;
    var finish = function (name, type, data) {
      if (settled) return;
      settled = true;
      input.remove();
      onPicked(name, type, data);
    };
    input.addEventListener('cancel', function () { finish(null, '', null); });
    input.addEventListener('change', function () {
      var file = input.files && input.files[0];
      if (!file) { finish(null, '', null); return; }
      file.arrayBuffer().then(function (buffer) {
        var bytes = new Uint8Array(buffer);
        var parts = [];
        for (var i = 0; i < bytes.length; i += 0x8000) parts.push(String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000)));
        finish(file.name, file.type || '', parts.join(''));
      }, function () { finish(file.name, file.type || '', null); });
    });
    document.body.appendChild(input);
    input.click();
  }""",
)

private fun newArray(): JsAny = js("[]")

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun pushFile(list: JsAny, name: String, mime: String, data: String): Unit = js(
    """{
    var bytes = new Uint8Array(data.length);
    for (var i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
    list.push(new File([bytes], name, { type: mime }));
  }""",
)

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun openBlobInTab(data: String, mime: String): Boolean = js(
    """{
    var bytes = new Uint8Array(data.length);
    for (var i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
    var url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    var tab = window.open(url, '_blank');
    setTimeout(function () { URL.revokeObjectURL(url); }, 300000);
    if (!tab) return false;
    tab.opener = null;
    return true;
  }""",
)

/** The share sheet when [share] and the browser can share these files; otherwise each goes to its downloads. */
@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun shareOrDownload(files: JsAny, title: String, share: Boolean): Unit = js(
    """{
    var downloadAll = function () {
      files.forEach(function (file) {
        var url = URL.createObjectURL(file);
        var link = document.createElement('a');
        link.href = url;
        link.download = file.name;
        document.body.appendChild(link);
        link.click();
        link.remove();
        setTimeout(function () { URL.revokeObjectURL(url); }, 60000);
      });
    };
    var data = { files: files, title: title };
    if (!share || !navigator.canShare || !navigator.canShare(data)) { downloadAll(); return; }
    navigator.share(data).catch(function (e) { if (!e || e.name !== 'AbortError') downloadAll(); });
  }""",
)
