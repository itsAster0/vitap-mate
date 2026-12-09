package vitapmate.features.docs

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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.PencilLine
import com.composables.icons.lucide.Share2
import com.composables.icons.lucide.Sheet
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.Utensils
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import vitapmate.core.Doc
import vitapmate.core.DocKind
import vitapmate.data.Docs
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.AppDialog
import vitapmate.ui.AppSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.Space
import vitapmate.ui.rememberAppSheetState
import vitapmate.ui.showToast

private val MENU_KINDS = setOf(DocKind.SPREADSHEET, DocKind.PDF, DocKind.IMAGE)

@OptIn(ExperimentalMaterial3Api::class, ExperimentalComposeUiApi::class)
@Composable
internal fun DocActions(doc: Doc, scope: CoroutineScope, onDismiss: () -> Unit) {
    val shareSingleDoc = rememberSingleDocSharer()
    val openDocExternally = rememberDocExternalOpener()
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
                        Action(Lucide.Utensils, "Show as mess menu", "docs.action.menu") { close { onDismiss(); MessImport.show(doc) } }
                    }
                    Action(Lucide.Share2, "Share", "docs.action.share") { close { onDismiss(); act("share") { shareSingleDoc(doc) } } }
                    Action(Lucide.ExternalLink, "Open with…", "docs.action.open_with") { close { onDismiss(); act("open_with") { openDocExternally(doc) } } }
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

@Composable
private fun Action(icon: ImageVector, label: String, tag: String, tint: Color = Color.Unspecified, fill: Color = Color.Transparent, onClick: () -> Unit) {
    val pill = if (fill == Color.Transparent) Modifier else Modifier.padding(start = Space.md, top = Space.xs, end = Space.md).clip(AppTheme.shapes.pill)
    ListItem(
        modifier = Modifier.testTag(tag).then(pill).clickable(onClick = onClick).padding(horizontal = Space.sm),
        leadingContent = { Icon(icon, null, Modifier.padding(end = 4.dp), tint = if (tint == Color.Unspecified) MaterialTheme.colorScheme.onSurfaceVariant else tint) },
        shapes = ListItemDefaults.shapes(RectangleShape),
        colors = ListItemDefaults.colors(containerColor = fill),
        elevation = ListItemDefaults.elevation(0.dp),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
    ) { Text(label, color = if (tint == Color.Unspecified) MaterialTheme.colorScheme.onSurface else tint) }
}
