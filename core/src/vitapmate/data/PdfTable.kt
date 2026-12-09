package vitapmate.data

class PdfTable(val title: String, val header: List<String>, val weights: List<Float>, val rows: List<List<String>>)

/** Draws A4 pages one after another, in points from the top left. */
internal interface PdfCanvas {
    fun newPage()

    /** [text] with its baseline at [y], cut with an ellipsis at [width]. */
    fun text(text: String, x: Float, y: Float, width: Float, size: Float, bold: Boolean, argb: Int)

    fun rule(fromX: Float, toX: Float, y: Float, argb: Int)
}

internal const val PDF_WIDTH = 595
internal const val PDF_HEIGHT = 842
private const val MARGIN = 40f
private const val ROW = 20f
private const val INK = 0xFF1C1C1F.toInt()
private const val INK_SOFT = 0xFF3F3F46.toInt()
private const val INK_MUTED = 0xFF6A6A75.toInt()
private const val RULE = 0xFFD0D0D6.toInt()

internal fun PdfCanvas.draw(title: String, lines: List<String>, tables: List<PdfTable>) {
    val width = PDF_WIDTH - 2 * MARGIN
    newPage()
    var y = MARGIN
    fun room(height: Float) {
        if (y + height <= PDF_HEIGHT - MARGIN) return
        newPage()
        y = MARGIN
    }
    fun line(s: String, size: Float, bold: Boolean, argb: Int) = text(s, MARGIN, y, width, size, bold, argb)
    fun row(cells: List<String>, weights: List<Float>, header: Boolean) {
        room(ROW)
        y += ROW
        var x = MARGIN
        cells.forEachIndexed { i, cell ->
            val w = width * weights[i] / weights.sum()
            text(cell, x, y, w - 8, if (header) 8.5f else 9.5f, header, if (header) INK_MUTED else INK)
            x += w
        }
        rule(MARGIN, PDF_WIDTH - MARGIN, y + 6, RULE)
    }
    y += 22
    line(title, 20f, true, INK)
    lines.forEach {
        y += 15
        line(it, 10f, false, INK_MUTED)
    }
    tables.forEach { t ->
        // A table's title stays with its header and first row.
        room(26 + ROW * 2)
        if (t.title.isNotEmpty()) {
            y += 26
            line(t.title, 12f, true, INK_SOFT)
        }
        row(t.header, t.weights, true)
        t.rows.forEach { row(it, t.weights, false) }
    }
}
