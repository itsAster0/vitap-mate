package vitapmate.data

import java.io.File
import java.util.zip.ZipFile
import javax.xml.XMLConstants
import javax.xml.parsers.DocumentBuilder
import javax.xml.parsers.DocumentBuilderFactory
import javax.xml.parsers.ParserConfigurationException
import org.w3c.dom.Document
import org.w3c.dom.Element
import org.xml.sax.SAXException

private const val MAX_ROWS = 500
private const val MAX_COLS = 50

private const val FEATURE_DISALLOW_DOCTYPE = "http://apache.org/xml/features/disallow-doctype-decl"
private const val FEATURE_EXTERNAL_GENERAL_ENTITIES = "http://xml.org/sax/features/external-general-entities"
private const val FEATURE_EXTERNAL_PARAMETER_ENTITIES = "http://xml.org/sax/features/external-parameter-entities"
private const val FEATURE_LOAD_EXTERNAL_DTD = "http://apache.org/xml/features/nonvalidating/load-external-dtd"
private const val ACCESS_EXTERNAL_DTD = "http://javax.xml.XMLConstants/property/accessExternalDTD"
private const val ACCESS_EXTERNAL_SCHEMA = "http://javax.xml.XMLConstants/property/accessExternalSchema"

/**
 * An .xlsx/.xlsm file as sheet name → rows of cell text, in workbook order; empty cells (and the
 * covered part of a merged range) are "". The Flutter app's `decodeSpreadsheetTables`, with the
 * platform's zip and XML parser instead of a package. Legacy .xls and .ods are refused.
 */
fun readSpreadsheet(file: File): Map<String, List<List<String>>> = ZipFile(file).use { zip ->
    val builder = secureDocumentBuilder()
    fun xml(name: String): Document? = zip.getEntry(name)?.let { e ->
        zip.getInputStream(e).use(builder::parse).also { doc ->
            if (doc.doctype != null) throw SAXException("DOCTYPE declarations are not allowed")
        }
    }
    fun Element.all(tag: String): List<Element> = getElementsByTagName(tag).let { l -> List(l.length) { l.item(it) as Element } }
    fun Document.all(tag: String) = documentElement.all(tag)

    // A shared string is its runs' text; reading aids (rPh, furigana) are not part of it.
    val strings = xml("xl/sharedStrings.xml")?.all("si").orEmpty().map { si ->
        si.all("t").filter { (it.parentNode as? Element)?.tagName != "rPh" }.joinToString("") { it.textContent }
    }
    val targets = xml("xl/_rels/workbook.xml.rels")?.all("Relationship").orEmpty()
        .associate { it.getAttribute("Id") to it.getAttribute("Target").removePrefix("/xl/").removePrefix("/") }
    val sheets = xml("xl/workbook.xml")?.all("sheet").orEmpty().mapNotNull { s -> targets[s.getAttribute("r:id")]?.let { s.getAttribute("name") to "xl/$it" } }
    if (sheets.isEmpty()) error("Not an .xlsx spreadsheet.")
    sheets.associate { (name, path) ->
        val cells = sortedMapOf<Int, MutableMap<Int, String>>()
        xml(path)?.all("row").orEmpty().forEachIndexed { i, row ->
            val r = row.getAttribute("r").toIntOrNull()?.minus(1) ?: i
            if (r !in 0 until MAX_ROWS) return@forEachIndexed
            row.all("c").forEachIndexed { j, c ->
                val col = c.getAttribute("r").takeIf { it.isNotEmpty() }?.let(::columnOf) ?: j
                if (col !in 0 until MAX_COLS) return@forEachIndexed
                val raw = c.all("v").firstOrNull()?.textContent ?: c.all("t").joinToString("") { it.textContent }
                val text = when (c.getAttribute("t")) {
                    "s" -> raw.toIntOrNull()?.let(strings::getOrNull).orEmpty()
                    "b" -> if (raw == "1") "TRUE" else "FALSE"
                    "inlineStr", "str", "e" -> raw
                    else -> raw.removeSuffix(".0")
                }
                if (text.isNotEmpty()) cells.getOrPut(r) { mutableMapOf() }[col] = text
            }
        }
        val width = (cells.values.flatMap { it.keys }.maxOrNull() ?: -1) + 1
        name to if (cells.isEmpty()) emptyList() else (0..cells.lastKey()).map { r -> List(width) { c -> cells[r]?.get(c).orEmpty() } }
    }
}

private fun secureDocumentBuilder(): DocumentBuilder {
    val factory = DocumentBuilderFactory.newInstance()
    factory.isExpandEntityReferences = false
    // Android's Harmony parser omits some Apache/JAXP feature URIs; try each and keep the
    // doctype + EntityResolver checks below as defense in depth on both JVM and Android.
    for ((feature, value) in listOf(
        XMLConstants.FEATURE_SECURE_PROCESSING to true,
        FEATURE_DISALLOW_DOCTYPE to true,
        FEATURE_EXTERNAL_GENERAL_ENTITIES to false,
        FEATURE_EXTERNAL_PARAMETER_ENTITIES to false,
        FEATURE_LOAD_EXTERNAL_DTD to false,
    )) {
        try {
            factory.setFeature(feature, value)
        } catch (_: ParserConfigurationException) {
            // Unsupported by the platform's parser implementation; covered by the resolver/doctype guard.
        }
    }
    try {
        factory.isXIncludeAware = false
    } catch (_: UnsupportedOperationException) {
        // Unsupported by Android's Harmony DocumentBuilderFactory.
    }
    for (attr in listOf(ACCESS_EXTERNAL_DTD, ACCESS_EXTERNAL_SCHEMA)) {
        try {
            factory.setAttribute(attr, "")
        } catch (_: IllegalArgumentException) {
            // Unsupported by the platform's parser implementation.
        }
    }
    return factory.newDocumentBuilder().apply {
        setEntityResolver { _, _ -> throw SAXException("External entities are disabled") }
    }
}

/** "AB12" → 27 (zero-based column); -1 for invalid or overflowing references. */
private fun columnOf(ref: String): Int {
    val letters = ref.takeWhile(Char::isLetter)
    if (letters.isEmpty() || letters.length > 4) return -1
    var n = 0
    for (ch in letters) {
        val upper = ch.uppercaseChar()
        if (upper !in 'A'..'Z') return -1
        n = n * 26 + (upper - 'A' + 1)
    }
    return n - 1
}
