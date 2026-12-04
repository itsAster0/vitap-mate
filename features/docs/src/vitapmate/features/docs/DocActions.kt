package vitapmate.features.docs

import vitapmate.ui.startSafely
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.input.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.style.TextOverflow
import androidx.core.content.FileProvider
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.PencilLine
import com.composables.icons.lucide.Share2
import com.composables.icons.lucide.Sheet
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.Utensils
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import vitapmate.domain.Doc
import vitapmate.domain.DocKind
import vitapmate.data.Docs
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.AppDialog
import vitapmate.ui.AppTheme
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.showToast
import vitapmate.data.attempt
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.dp
import vitapmate.ui.Radii
import vitapmate.ui.Space
import vitapmate.ui.AppSheet
import vitapmate.ui.rememberAppSheetState

/**
 * [doc]'s content URI in the download folder, shared as is; a plain file (Android 9 and older,
 * when the public Downloads wasn't writable) goes through the app's FileProvider instead. Null
 * while the document is still being moved there from app storage (a toast says so).
 */
private fun uriOf(context: Context, doc: Doc): Uri? = Docs.uriOf(doc)?.let { uri ->
    val path = uri.path
    if (uri.scheme == "file" && path != null) FileProvider.getUriForFile(context, "${context.packageName}.logs", java.io.File(path)) else uri
} ?: run {
    showToast("Not ready yet", "This document is still moving to your download folder.")
    null
}

private fun mimeOf(doc: Doc): String =
    MimeTypeMap.getSingleton().getMimeTypeFromExtension(doc.file.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"

/** Shares several [docs] at once through the share sheet (one goes through [share]). */
internal fun shareAll(context: Context, docs: List<Doc>) {
    if (docs.size == 1) return share(context, docs.single())
    val uris = docs.map { uriOf(context, it) ?: return }
    val types = docs.map(::mimeOf).distinct()
    val send = Intent(Intent.ACTION_SEND_MULTIPLE)
        .setType(types.singleOrNull() ?: types.map { it.substringBefore('/') }.distinct().singleOrNull()?.let { "$it/*" } ?: "*/*")
        .putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(docs.first().name, uris.first()).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
    context.startSafely(Intent.createChooser(send, "${docs.size} documents"), SRC)
}

/** Shares [doc] through the share sheet. */
internal fun share(context: Context, doc: Doc) {
    val uri = uriOf(context, doc) ?: return
    val send = Intent(Intent.ACTION_SEND).setType(mimeOf(doc)).putExtra(Intent.EXTRA_STREAM, uri).putExtra(Intent.EXTRA_SUBJECT, doc.name)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(doc.name, uri)
    context.startSafely(Intent.createChooser(send, doc.name), SRC)
}

/** Opens [doc] in another app; a toast when none can. */
internal fun openWith(context: Context, doc: Doc) {
    val view = Intent(Intent.ACTION_VIEW).setDataAndType(uriOf(context, doc) ?: return, mimeOf(doc)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    try {
        context.startActivity(Intent.createChooser(view, doc.name))
    } catch (_: ActivityNotFoundException) {
        showToast("No app can open this", "Install one that reads this kind of file.")
    }
}

/** Kinds a document can be shown as the mess menu from: read as a table, or shown as is. */
private val MENU_KINDS = setOf(DocKind.SPREADSHEET, DocKind.PDF, DocKind.IMAGE)

/** What a long press on a document offers, in a sheet; the dialogs it opens are drawn here too. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalComposeUiApi::class)
@Composable
internal fun DocActions(doc: Doc, scope: CoroutineScope, onDismiss: () -> Unit) {
    val context = LocalContext.current
    // The sheet's own scope ends with it; [act] runs on the screen's [scope].
    val sheetScope = rememberCoroutineScope()
    var dialog by remember { mutableStateOf<String?>(null) }
    val sheet = rememberAppSheetState()
    fun act(name: String, block: suspend (String) -> Unit) {
        scope.launch {
            attempt {
                flow("docs.$name") { f ->
                    block(f)
                    Log.info(SRC, name, f, mapOf("kind" to doc.kind.name, "count" to "${Docs.docs.size}"))
                }
            }.onFailure { e ->
                Log.warn(SRC, "$name failed: ${e::class.simpleName}")
                showToast("Something went wrong", "Please try again.")
            }
        }
    }
    // Closes the sheet first, then runs [then].
    fun close(then: () -> Unit) {
        sheetScope.launch { sheet.hide() }.invokeOnCompletion { then() }
    }

    if (dialog == null) {
        AppSheet(onDismiss, "docs.actions", sheet, MaterialTheme.colorScheme.surface) {
            CompositionLocalProvider(LocalContentPadding provides PaddingValues()) {
                Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = Space.sm)) {
                    Text(
                        doc.name,
                        Modifier.padding(horizontal = Space.xl).padding(bottom = Space.sm),
                        style = MaterialTheme.typography.titleLargeEmphasized,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Action(Lucide.PencilLine, "Rename", "docs.action.rename") { close { dialog = "rename" } }
                    if (doc.asMessMenu) {
                        val label = if (doc.kind == DocKind.SPREADSHEET) "Show as spreadsheet" else "Stop showing as mess menu"
                        Action(Lucide.Sheet, label, "docs.action.menu") { close { onDismiss(); act("menu") { Docs.setMessMenu(doc.id, false) } } }
                    } else if (doc.kind in MENU_KINDS) {
                        // Read and previewed first, as an import is.
                        Action(Lucide.Utensils, "Show as mess menu", "docs.action.menu") { close { onDismiss(); MessImport.show(doc) } }
                    }
                    Action(Lucide.Share2, "Share", "docs.action.share") { close { onDismiss(); act("share") { share(context, doc) } } }
                    Action(Lucide.ExternalLink, "Open with…", "docs.action.open_with") { close { onDismiss(); act("open_with") { openWith(context, doc) } } }
                    Action(Lucide.Trash2, "Delete", "docs.action.delete", AppTheme.tones.danger.base, AppTheme.tones.danger.subtle) { close { dialog = "delete" } }
                }
            }
        }
    }
    when (dialog) {
        "rename" -> {
            val name = remember { TextFieldState(doc.name, TextRange(0, doc.name.length)) }
            val focus = remember { FocusRequester() }
            LaunchedEffect(Unit) { focus.requestFocus() }
            AppDialog(
                onDismiss,
                "Rename document",
                "Save",
                { onDismiss(); act("rename") { Docs.rename(doc.id, name.text.toString()) } },
                confirmEnabled = name.text.isNotBlank(),
                confirmTag = "docs.rename.save",
            ) {
                OutlinedTextField(
                    name,
                    Modifier.fillMaxWidth().focusRequester(focus).testTag("docs.rename.field"),
                    textStyle = MaterialTheme.typography.bodyLarge,
                    lineLimits = TextFieldLineLimits.SingleLine,
                )
            }
        }
        "delete" -> AppDialog(
            onDismiss,
            "Delete \"${doc.name}\"?",
            "Delete",
            { onDismiss(); act("delete") { Docs.remove(doc.id) } },
            icon = Lucide.Trash2,
            danger = true,
            confirmTag = "docs.delete.confirm",
        )
    }
}

/** A row in the sheet; a [fill] (Delete's danger tint) sets it apart as a pill. */
@Composable
private fun Action(icon: ImageVector, label: String, tag: String, tint: Color = Color.Unspecified, fill: Color = Color.Transparent, onClick: () -> Unit) {
    val pill = if (fill == Color.Transparent) Modifier else Modifier.padding(start = Space.md, top = Space.xs, end = Space.md).clip(RoundedCornerShape(Radii.pill))
    // The pre-Expressive list item: square, 16/8 dp padding, 16 dp after the icon (12 + 4 here).
    ListItem(
        modifier = Modifier.testTag(tag).then(pill).clickable(onClick = onClick).padding(horizontal = Space.sm),
        leadingContent = { Icon(icon, null, Modifier.padding(end = 4.dp), tint = if (tint == Color.Unspecified) MaterialTheme.colorScheme.onSurfaceVariant else tint) },
        shapes = ListItemDefaults.shapes(RectangleShape),
        colors = ListItemDefaults.colors(containerColor = fill),
        elevation = ListItemDefaults.elevation(0.dp),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
    ) { Text(label, color = if (tint == Color.Unspecified) MaterialTheme.colorScheme.onSurface else tint) }
}
