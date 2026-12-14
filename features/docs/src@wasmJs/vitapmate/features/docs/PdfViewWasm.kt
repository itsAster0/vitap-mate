package vitapmate.features.docs

import vitapmate.core.Doc

// shortcut: no in-app PDF pages on web; add a renderer (pdf.js) once a dependency is agreed.

/**
 * A page can't draw PDF pages without a PDF library (the browser's viewer has no API), so the
 * viewer shows it can't read the file and "Open with…" opens it in the browser's own viewer.
 */
internal actual fun openPdfDocument(doc: Doc): PdfDocument =
    throw UnsupportedOperationException("PDF pages can't be drawn in the browser")
