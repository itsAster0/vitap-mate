package vitapmate.data

import vitapmate.core.Doc
import vitapmate.core.MessTable

// shortcut: web doesn't unzip spreadsheets yet; port Spreadsheet.kt when mess menu import comes to web.
actual fun messTables(doc: Doc): List<MessTable> =
    throw UnsupportedOperationException("spreadsheets can't be read on web yet")
