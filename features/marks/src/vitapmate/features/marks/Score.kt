package vitapmate.features.marks

import vitapmate.core.Assessment
import vitapmate.core.ClassKind
import vitapmate.core.MarksCourse
import vitapmate.core.ScoreBand

internal fun Double.marks(): String = formatHalfUp(scale = 2, stripTrailingZeros = true)

internal fun Double.percentLabel(): String = "${formatHalfUp(scale = 0, stripTrailingZeros = false)}%"

internal val Assessment.scoreLabel: String
    get() = if (band == ScoreBand.ABSENT) "Absent" else scored?.let { "${it.marks()} / ${max.marks()}" } ?: "Not posted"

internal val MarksCourse.isLab get() = kind == ClassKind.LAB

internal val MarksCourse.toCome get() = (100.0 - maxWeighted).coerceAtLeast(0.0)

private fun Double.formatHalfUp(scale: Int, stripTrailingZeros: Boolean): String {
    if (!isFinite()) return toString()
    val raw = toString()
    val negative = raw.startsWith('-')
    val unsigned = if (negative) raw.substring(1) else raw
    val eIdx = unsigned.indexOfFirst { it == 'E' || it == 'e' }
    val mantissa = if (eIdx >= 0) unsigned.substring(0, eIdx) else unsigned
    val exp = if (eIdx >= 0) unsigned.substring(eIdx + 1).toInt() else 0
    val dotIdx = mantissa.indexOf('.')
    val intPart = if (dotIdx >= 0) mantissa.substring(0, dotIdx) else mantissa
    val fracPart = if (dotIdx >= 0) mantissa.substring(dotIdx + 1) else ""
    val combined = intPart + fracPart
    val firstNonZero = combined.indexOfFirst { it != '0' }
    if (firstNonZero < 0) return zeroString(scale, stripTrailingZeros)

    val digits = combined.substring(firstNonZero)
    val dotPos = intPart.length + exp - firstNonZero
    val cut = dotPos + scale
    if (cut < 0) return zeroString(scale, stripTrailingZeros)

    val kept = CharArray(cut) { i -> if (i < digits.length) digits[i] else '0' }
    val roundUp = cut < digits.length && digits[cut] >= '5'
    val rounded = if (roundUp) incrementDigits(kept) else kept
    if (rounded.all { it == '0' }) return zeroString(scale, stripTrailingZeros)

    val padded = if (rounded.size <= scale) {
        CharArray(scale + 1) { i ->
            val src = i - (scale + 1 - rounded.size)
            if (src < 0) '0' else rounded[src]
        }
    } else {
        rounded
    }
    val intLen = padded.size - scale
    val out = StringBuilder(padded.size + 2)
    if (negative) out.append('-')
    out.appendRange(padded, 0, intLen)
    if (scale > 0) {
        var fracEnd = padded.size
        if (stripTrailingZeros) {
            while (fracEnd > intLen && padded[fracEnd - 1] == '0') fracEnd--
        }
        if (fracEnd > intLen) {
            out.append('.')
            out.appendRange(padded, intLen, fracEnd)
        }
    }
    return out.toString()
}

private fun incrementDigits(digits: CharArray): CharArray {
    val out = digits.copyOf()
    for (i in out.lastIndex downTo 0) {
        if (out[i] < '9') {
            out[i] = out[i] + 1
            return out
        }
        out[i] = '0'
    }
    return CharArray(out.size + 1) { i -> if (i == 0) '1' else '0' }
}

private fun zeroString(scale: Int, stripTrailingZeros: Boolean): String =
    if (scale == 0 || stripTrailingZeros) "0" else "0." + "0".repeat(scale)
