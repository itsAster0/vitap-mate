package vitapmate.features.docs

import vitapmate.ui.rememberHaptics
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.FileX
import com.composables.icons.lucide.LocateFixed
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Search
import com.composables.icons.lucide.X
import vitapmate.platform.IoDispatcher
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.core.DocKind
import vitapmate.data.Docs
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.ChoiceChip
import vitapmate.ui.EmptyView
import vitapmate.ui.IconAction
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.Space
import vitapmate.ui.system.IconActionKind

@Composable
internal fun DocViewer(id: String) {
    if (!Docs.isLoaded) return Loading()
    val doc = Docs.byId(id) ?: return EmptyView(Lucide.FileX, "Document not found", Modifier.testTag("docs.viewer.missing"))
    LaunchedEffect(id) {
        flow("docs.view") { f ->
            Log.info(SRC, "view", f, mapOf("kind" to doc.kind.name, "bytes" to "${doc.size}", "menu" to "${doc.asMessMenu}"))
            Docs.opened(id)
        }
    }
    LaunchedEffect(doc) { StateRegistry.report("ui.docs.viewer", mapOf("kind" to doc.kind.name, "menu" to doc.asMessMenu, "page" to doc.page, "zoom" to doc.zoom)) }
    Box(Modifier.fillMaxSize().padding(LocalContentPadding.current).testTag("docs.viewer")) { DocContent(doc, embedded = false) }
}

@Composable
internal fun DocContent(doc: Doc, embedded: Boolean, inTab: Boolean = false) {
    var failed by remember(doc.uri) { mutableStateOf<Throwable?>(null) }
    val fail: (Throwable) -> Unit = { e ->
        Log.warn(SRC, "unreadable: ${e::class.simpleName}", fields = mapOf("kind" to doc.kind.name))
        failed = e
    }
    // The file lives in the download folder, where a file manager can delete it.
    val there by produceState<Boolean?>(null, doc.uri) { value = withContext(IoDispatcher) { canOpenDoc(doc) } }
    when (there) {
        null -> return Loading()
        false -> return EmptyView(Lucide.FileX, "File missing")
        true -> Unit
    }
    failed?.let { e ->
        if (e !is UnsupportedOperationException || doc.kind != DocKind.PDF) return EmptyView(Lucide.FileX, "Couldn't read this file")
        // The browser draws no PDF pages in the app; its own viewer opens the file to read, print or save.
        val openDocExternally = rememberDocExternalOpener()
        return EmptyView(
            Lucide.ExternalLink,
            doc.name,
            Modifier.testTag("docs.viewer.external"),
            message = "Opens in your browser's PDF viewer, where you can also print or save it.",
            action = { Button({ openDocExternally(doc) }) { Text("Open PDF") } },
        )
    }
    when {
        doc.kind == DocKind.SPREADSHEET && doc.asMessMenu -> ActiveMessMenu(compact = embedded, inTab = inTab)
        doc.kind == DocKind.PDF -> PdfDocumentView(doc, embedded, fail)
        doc.kind == DocKind.IMAGE -> ImageView(doc, embedded, fail)
        doc.kind == DocKind.SPREADSHEET -> SheetView(doc, embedded, fail)
        doc.kind == DocKind.TEXT -> TextView(doc, embedded, fail)
        else -> {
            val openDocExternally = rememberDocExternalOpener()
            EmptyView(Lucide.ExternalLink, doc.name, action = { Button({ openDocExternally(doc) }, variant = ButtonVariant.Outline) { Text("Open with…") } })
        }
    }
}

@Composable
private fun ImageView(doc: Doc, embedded: Boolean, onFailed: (Throwable) -> Unit) {
    val image by produceState<ImageBitmap?>(null, doc.uri) {
        value = attempt { withContext(IoDispatcher) { loadDocImage(doc) } }.onFailure(onFailed).getOrNull()
    }
    val zoom = rememberZoom()
    Box(Modifier.fillMaxSize().zoomGestures(zoom, list = false).testTag("docs.viewer.image"), Alignment.Center) {
        image?.let { Image(it, null, Modifier.fillMaxSize().zoomed(zoom)) } ?: Loading()
        if (!embedded) Recenter(zoom)
    }
}

@Composable
private fun TextView(doc: Doc, embedded: Boolean, onFailed: (Throwable) -> Unit) {
    val text by produceState<String?>(null, doc.uri) {
        value = attempt { withContext(IoDispatcher) { loadDocText(doc) } }.onFailure(onFailed).getOrNull()
    }
    var query by rememberSaveable { mutableStateOf("") }
    val body = text ?: return Loading()
    val needle = query.trim().lowercase()
    val lines = remember(body, needle) {
        if (needle.isEmpty()) body.split('\n') else body.split('\n').filter { needle in it.lowercase() }.take(100)
    }
    val highlight = MaterialTheme.colorScheme.primary.copy(alpha = 0.24f)
    Column(Modifier.fillMaxSize().testTag("docs.viewer.text")) {
        if (!embedded) ViewerSearch(query) { query = it }
        SelectionContainer {
            LazyColumn(Modifier.fillMaxSize().padding(horizontal = Space.sm).background(AppTheme.colors.card, MaterialTheme.shapes.medium).padding(Space.md)) {
                if (lines.isEmpty()) item { Text("No matches found.", color = MaterialTheme.colorScheme.onSurfaceVariant) }
                items(lines) { line ->
                    Text(marked(line, needle, highlight), fontSize = 13.sp, lineHeight = 19.sp)
                }
            }
        }
    }
}

private fun marked(text: String, needle: String, color: Color): AnnotatedString = buildAnnotatedString {
    append(text)
    if (needle.isEmpty()) return@buildAnnotatedString
    var at = text.lowercase().indexOf(needle)
    while (at >= 0) {
        addStyle(SpanStyle(background = color, fontWeight = FontWeight.ExtraBold), at, at + needle.length)
        at = text.lowercase().indexOf(needle, at + needle.length)
    }
}

@Composable
private fun SheetView(doc: Doc, embedded: Boolean, onFailed: (Throwable) -> Unit) {
    val tables by produceState<Map<String, List<List<String>>>?>(null, doc.uri) {
        value = attempt { withContext(IoDispatcher) { loadDocSpreadsheet(doc) } }.onFailure(onFailed).getOrNull()
    }
    var sheet by rememberSaveable { mutableIntStateOf(0) }
    var query by rememberSaveable { mutableStateOf("") }
    val data = tables ?: return Loading()
    if (data.isEmpty()) return EmptyView(Lucide.FileX, "No readable sheets")
    val names = data.keys.toList()
    val picked = sheet.coerceIn(0, names.lastIndex)
    val needle = query.trim().lowercase()
    val rows = remember(data, picked, needle) {
        data.getValue(names[picked]).filter { row -> row.any { it.isNotEmpty() } && (needle.isEmpty() || row.any { needle in it.lowercase() }) }
    }
    val highlight = MaterialTheme.colorScheme.primary.copy(alpha = 0.24f)
    val border = AppTheme.colors.border
    Column(Modifier.fillMaxSize().testTag("docs.viewer.sheet")) {
        if (!embedded) ViewerSearch(query) { query = it }
        if (names.size > 1) {
            LazyRow(contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = Space.sm), horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                itemsIndexed(names) { i, name -> val haptics = rememberHaptics(); ChoiceChip(i == picked, { haptics.tick(); sheet = i }, name, Modifier.testTag("docs.viewer.sheet.$i")) }
            }
        }
        val tableWidth = CELL * (rows.maxOfOrNull { it.size } ?: 0)
        Box(Modifier.fillMaxSize().horizontalScroll(rememberScrollState())) {
            LazyColumn(Modifier.width(tableWidth + Space.lg).padding(Space.sm)) {
                items(rows) { row ->
                    Row {
                        row.forEach { cell ->
                            Text(
                                marked(cell, needle, highlight),
                                Modifier.width(CELL).border(0.5.dp, border).padding(6.dp),
                                style = MaterialTheme.typography.bodySmall,
                                maxLines = 6,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }
    }
}

private val CELL = 132.dp

@Composable
private fun ViewerSearch(query: String, onChange: (String) -> Unit) {
    TextField(
        vitapmate.ui.rememberSyncedTextFieldState(query, onChange),
        Modifier.fillMaxWidth().padding(Space.sm).testTag("docs.viewer.search"),
        placeholder = { Text("Search document") },
        leadingIcon = { Icon(Lucide.Search, null) },
        trailingIcon = { if (query.isNotEmpty()) IconAction({ onChange("") }, "Clear search") { Icon(Lucide.X, "Clear search") } },
        lineLimits = TextFieldLineLimits.SingleLine,
        shape = AppTheme.shapes.pill,
        colors = TextFieldDefaults.colors(focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent),
    )
}

@Composable
internal fun androidx.compose.foundation.layout.BoxScope.Recenter(zoom: ZoomState) {
    if (zoom.scale > 1.01f) {
        IconAction(zoom::reset, "Re-centre", Modifier.align(Alignment.BottomEnd).padding(Space.md).testTag("docs.viewer.recenter"), kind = IconActionKind.Tonal) {
            Icon(Lucide.LocateFixed, "Re-centre")
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun Loading() = Box(Modifier.fillMaxSize(), Alignment.Center) { LoadingIndicator() }

internal const val SRC = "ui.docs"
