package vitapmate.data

import java.io.File
import vitapmate.core.Doc
import vitapmate.core.MessTable

actual fun messTables(doc: Doc): List<MessTable> = Docs.withFile(doc, ::readSpreadsheet).map { (name, rows) -> MessTable(name, rows) }

fun messTables(file: File): List<MessTable>? = attempt { readSpreadsheet(file) }.getOrNull()?.map { (name, rows) -> MessTable(name, rows) }
