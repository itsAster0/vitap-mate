package vitapmate.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** The words of a search, split at any whitespace. */
fun searchTokens(query: String): List<String> = buildList {
    val token = StringBuilder()
    for (c in "$query ") {
        if (!c.isWhitespace()) {
            token.append(c)
        } else if (token.isNotEmpty()) {
            add(token.toString())
            token.clear()
        }
    }
}

/** Where the words of [query] appear in [text]: sorted, with overlapping and touching matches merged. */
fun findHighlightRanges(text: String, query: String): List<IntRange> =
    searchTokens(query).distinct().flatMap { token ->
        // Searches `text` itself: lowercase() can change its length, which would shift the ranges.
        generateSequence(text.indexOf(token, ignoreCase = true)) { text.indexOf(token, it + 1, ignoreCase = true) }
            .takeWhile { it >= 0 }
            .map { it..<it + token.length }
            .toList()
    }.mergeRanges()

/** These ranges sorted, with overlapping and touching ones joined. */
fun List<IntRange>.mergeRanges(): List<IntRange> = sortedBy { it.first }.fold(mutableListOf()) { merged, range ->
    val last = merged.lastOrNull()
    if (last != null && range.first <= last.last + 1) {
        merged[merged.lastIndex] = last.first..maxOf(last.last, range.last)
    } else {
        merged += range
    }
    merged
}

/** These ranges in a text that has [offset] characters before the one they were found in. */
fun List<IntRange>.shiftedBy(offset: Int): List<IntRange> = map { it.first + offset..it.last + offset }

internal fun highlightedText(text: String, ranges: List<IntRange>, color: Color, fontWeight: FontWeight): AnnotatedString =
    buildAnnotatedString {
        append(text)
        val style = SpanStyle(color = color, fontWeight = fontWeight)
        ranges.forEach { addStyle(style, it.first, it.last + 1) }
    }

/** The part of this range on a line that shows the characters from [lineStart] until [lineEnd], if any. */
internal fun IntRange.onLine(lineStart: Int, lineEnd: Int): IntRange? =
    (maxOf(first, lineStart)..minOf(last, lineEnd - 1)).takeUnless { it.isEmpty() }

/** [text] with every match of [query] on a rounded highlight. */
@Composable
fun HighlightedText(
    text: String,
    query: String,
    style: TextStyle,
    color: Color,
    modifier: Modifier = Modifier,
    highlightWeight: FontWeight = FontWeight.SemiBold,
    maxLines: Int = Int.MAX_VALUE,
) {
    val ranges = remember(text, query) { findHighlightRanges(text, query) }
    HighlightedText(text, ranges, style, color, modifier, highlightWeight, maxLines)
}

/** [text] with a rounded highlight behind each of [ranges], which are sorted and don't touch ([mergeRanges]). */
@Composable
fun HighlightedText(
    text: String,
    ranges: List<IntRange>,
    style: TextStyle,
    color: Color,
    modifier: Modifier = Modifier,
    highlightWeight: FontWeight = FontWeight.SemiBold,
    maxLines: Int = Int.MAX_VALUE,
) {
    val scheme = MaterialTheme.colorScheme
    val highlightBg = scheme.tertiaryContainer
    val highlightFg = readableOn(highlightBg, scheme.onTertiaryContainer)
    val marked = remember(text, ranges, highlightFg, highlightWeight) { highlightedText(text, ranges, highlightFg, highlightWeight) }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        marked,
        modifier.drawBehind { layout?.let { drawHighlights(it, ranges, highlightBg) } },
        style = style,
        color = color,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        onTextLayout = { layout = it },
    )
}

private fun DrawScope.drawHighlights(layout: TextLayoutResult, ranges: List<IntRange>, color: Color) {
    val textLength = layout.layoutInput.text.length
    val corner = CornerRadius(5.dp.toPx())
    val padX = 2.dp.toPx()
    // Around the letters, not the line box: tall lines would get tall pills, and wrapped ones would overlap.
    val letters = layout.layoutInput.style.fontSize.toPx() * LETTER_HEIGHT + 2 * 1.dp.toPx()
    for (range in ranges) {
        val shown = range.onLine(0, textLength) ?: continue
        val lastLine = layout.getLineForOffset(shown.last).coerceAtMost(layout.lineCount - 1)
        for (line in layout.getLineForOffset(shown.first)..lastLine) {
            // The visible end leaves out what the ellipsis replaced.
            val part = shown.onLine(layout.getLineStart(line), layout.getLineEnd(line, visibleEnd = true)) ?: continue
            // Boxes of characters: the position after a line's last character is already on the next line.
            val first = layout.getBoundingBox(part.first)
            val last = layout.getBoundingBox(part.last)
            val left = minOf(first.left, last.left) - padX
            val right = minOf(maxOf(first.right, last.right), size.width) + padX
            val lineTop = layout.getLineTop(line)
            val lineHeight = layout.getLineBottom(line) - lineTop
            val height = minOf(letters, lineHeight)
            drawRoundRect(color, Offset(left, lineTop + (lineHeight - height) / 2), Size(right - left, height), corner)
        }
    }
}

/** How tall a font's letters are, ascent to descent, for each unit of font size. */
private const val LETTER_HEIGHT = 1.2f
