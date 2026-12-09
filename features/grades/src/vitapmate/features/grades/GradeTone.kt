package vitapmate.features.grades

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import kotlin.math.round
import vitapmate.ui.AppTheme
import vitapmate.ui.Tone

@Composable
internal fun gradeTone(grade: String): Tone = AppTheme.tones.let {
    when (grade.trim().uppercase()) {
        "S" -> it.success
        "A" -> it.lab
        "B" -> it.accentTone
        "C", "D" -> it.warning
        "E", "F", "N" -> it.danger
        else -> MaterialTheme.colorScheme.run { Tone(outline, surfaceContainerHigh, onSurfaceVariant) }
    }
}

internal fun Double.fixed(decimals: Int): String {
    if (!isFinite()) return toString()
    val zero = if (decimals == 0) "0" else "0." + "0".repeat(decimals)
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
    if (firstNonZero < 0) return zero

    val digits = combined.substring(firstNonZero)
    val dotPos = intPart.length + exp - firstNonZero
    val cut = dotPos + decimals
    if (cut < 0) return zero

    val kept = CharArray(cut) { i -> if (i < digits.length) digits[i] else '0' }
    val roundUp = cut < digits.length && digits[cut] >= '5'
    val rounded = if (roundUp) incrementDigits(kept) else kept
    if (rounded.all { it == '0' }) return zero

    val padded = if (rounded.size <= decimals) {
        CharArray(decimals + 1) { i ->
            val src = i - (decimals + 1 - rounded.size)
            if (src < 0) '0' else rounded[src]
        }
    } else {
        rounded
    }
    val intLen = padded.size - decimals
    val out = StringBuilder(padded.size + 2)
    if (negative) out.append('-')
    out.appendRange(padded, 0, intLen)
    if (decimals > 0) {
        out.append('.')
        out.appendRange(padded, intLen, padded.size)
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

internal fun Double.fixed2(): String = fixed(2)

internal fun Double.creditsLabel(): String =
    if (this == round(this)) fixed(0) else fixed(1)
