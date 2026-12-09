package vitapmate.features.docs

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.core.MessTable
import vitapmate.data.Docs
import vitapmate.data.attempt
import vitapmate.data.messTables
import vitapmate.data.readSpreadsheet
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.showToast
import vitapmate.ui.startSafely

private val pickable = arrayOf(
    "application/pdf", "image/*", "text/*", "application/json", "application/xml",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "application/vnd.ms-excel.sheet.macroEnabled.12",
    "application/vnd.ms-excel", "application/vnd.oasis.opendocument.spreadsheet",
)

@Composable
internal actual fun DocsBackHandler(enabled: Boolean, onBack: () -> Unit) {
    BackHandler(enabled, onBack)
}

@Composable
internal actual fun rememberDocImportPicker(onImported: (Doc) -> Unit): () -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val currentOnImported by rememberUpdatedState(onImported)
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        scope.launch {
            attempt {
                flow("docs.import") { f ->
                    if (uri == null) return@flow Log.info(SRC, "import cancelled", f)
                    val doc = Docs.import(context, uri, f)
                    Log.info(SRC, "imported", f, mapOf("kind" to doc.kind.name, "bytes" to "${doc.size}", "count" to "${Docs.docs.size}"))
                    currentOnImported(doc)
                }
            }.onFailure { e ->
                Log.warn(SRC, "import failed: ${e::class.simpleName}")
                showToast("Couldn't add that file", "Please try another file.")
            }
        }
    }
    return remember(picker) { { picker.launch(pickable) } }
}

@Composable
internal actual fun rememberMessImportPicker(onPicked: (String) -> Unit): () -> Unit {
    val currentOnPicked by rememberUpdatedState(onPicked)
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        uri?.let { currentOnPicked(it.toString()) }
    }
    return remember(picker) {
        {
            try {
                picker.launch(pickable)
            } catch (_: ActivityNotFoundException) {
                showToast("Can't pick a file", "This phone has no app to choose files with.")
            }
        }
    }
}

@Composable
internal actual fun rememberStageMessFile(): suspend (String) -> StagedMessFile {
    val context = LocalContext.current
    return remember(context) {
        { rawUri ->
            val staged = Docs.stage(context, Uri.parse(rawUri))
            AndroidStagedMessFile(staged)
        }
    }
}

private class AndroidStagedMessFile(private val staged: Docs.Staged) : StagedMessFile {
    override val name: String get() = staged.name

    override suspend fun readTables(): List<MessTable>? = withContext(Dispatchers.IO) { messTables(staged.file) }

    override suspend fun saveToDocs(flow: String): Doc = Docs.save(staged.name, staged.mime, staged.file, "import", flow = flow)

    override fun delete() {
        staged.file.delete()
    }
}

@Composable
internal actual fun rememberDocExternalOpener(): (Doc) -> Unit {
    val context = LocalContext.current
    return remember(context) { { doc -> openDocExternallyAndroid(context, doc) } }
}

@Composable
internal actual fun rememberSingleDocSharer(): (Doc) -> Unit {
    val context = LocalContext.current
    return remember(context) { { doc -> shareSingleDocAndroid(context, doc) } }
}

@Composable
internal actual fun rememberMultiDocSharer(): (List<Doc>) -> Unit {
    val context = LocalContext.current
    return remember(context) { { docs -> shareMultipleDocsAndroid(context, docs) } }
}

internal actual fun canOpenDoc(doc: Doc): Boolean = Docs.exists(doc)

internal actual fun loadDocImage(doc: Doc): ImageBitmap {
    val bytes = Docs.readBytes(doc)
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / sample > 4096) sample *= 2
    val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
        ?: error("not an image")
    return bitmap.asImageBitmap()
}

internal actual fun loadDocText(doc: Doc): String = Docs.readBytes(doc).decodeToString().take(1_000_000)

internal actual fun loadDocSpreadsheet(doc: Doc): Map<String, List<List<String>>> = Docs.withFile(doc, ::readSpreadsheet)

private fun shareableUriOf(context: Context, doc: Doc): Uri? = Docs.shareableUriOf(context, doc) ?: run {
    showToast("Not ready yet", "This document is still moving to your download folder.")
    null
}

private fun shareMultipleDocsAndroid(context: Context, docs: List<Doc>) {
    if (docs.size == 1) return shareSingleDocAndroid(context, docs.single())
    val uris = docs.map { shareableUriOf(context, it) ?: return }
    val types = docs.map { Docs.mimeOf(it.file) }.distinct()
    val send = Intent(Intent.ACTION_SEND_MULTIPLE)
        .setType(types.singleOrNull() ?: types.map { it.substringBefore('/') }.distinct().singleOrNull()?.let { "$it/*" } ?: "*/*")
        .putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(docs.first().name, uris.first()).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
    context.startSafely(Intent.createChooser(send, "${docs.size} documents"), SRC)
}

private fun shareSingleDocAndroid(context: Context, doc: Doc) {
    val uri = shareableUriOf(context, doc) ?: return
    val send = Intent(Intent.ACTION_SEND)
        .setType(Docs.mimeOf(doc.file))
        .putExtra(Intent.EXTRA_STREAM, uri)
        .putExtra(Intent.EXTRA_SUBJECT, doc.name)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(doc.name, uri)
    context.startSafely(Intent.createChooser(send, doc.name), SRC)
}

private fun openDocExternallyAndroid(context: Context, doc: Doc) {
    val view = Intent(Intent.ACTION_VIEW)
        .setDataAndType(shareableUriOf(context, doc) ?: return, Docs.mimeOf(doc.file))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    try {
        context.startActivity(Intent.createChooser(view, doc.name))
    } catch (_: ActivityNotFoundException) {
        showToast("No app can open this", "Install one that reads this kind of file.")
    }
}
