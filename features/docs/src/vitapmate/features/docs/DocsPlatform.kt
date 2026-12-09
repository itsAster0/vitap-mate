package vitapmate.features.docs

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.ImageBitmap
import vitapmate.core.Doc

@Composable
internal expect fun DocsBackHandler(enabled: Boolean, onBack: () -> Unit)

/** Opens the system's file picker and adds the file picked to Docs. */
@Composable
internal expect fun rememberDocImportPicker(onImported: (Doc) -> Unit = {}): () -> Unit

/** Opens the system's file picker; [onPicked] gets the file's URI, for [rememberStageMessFile]. */
@Composable
internal expect fun rememberMessImportPicker(onPicked: (String) -> Unit): () -> Unit

@Composable
internal expect fun rememberStageMessFile(): suspend (String) -> StagedMessFile

@Composable
internal expect fun rememberDocExternalOpener(): (Doc) -> Unit

@Composable
internal expect fun rememberSingleDocSharer(): (Doc) -> Unit

@Composable
internal expect fun rememberMultiDocSharer(): (List<Doc>) -> Unit

// Blocking: off the main thread. The loaders throw when the file can't be read.

internal expect fun canOpenDoc(doc: Doc): Boolean

/** Decoded at most 4096 px on a side, so a camera photo fits a texture. */
internal expect fun loadDocImage(doc: Doc): ImageBitmap

internal expect fun loadDocText(doc: Doc): String

internal expect fun loadDocSpreadsheet(doc: Doc): Map<String, List<List<String>>>

internal expect fun openPdfDocument(doc: Doc): PdfDocument
