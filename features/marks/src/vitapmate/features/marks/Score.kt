package vitapmate.features.marks

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import java.math.BigDecimal
import java.math.RoundingMode
import vitapmate.core.Assessment
import vitapmate.core.ClassKind
import vitapmate.core.MarksCourse
import vitapmate.core.ScoreBand
import vitapmate.ui.AppTheme
import vitapmate.ui.Tone

@Composable
internal fun ScoreBand.tone(): Tone = AppTheme.tones.let {
    when (this) {
        ScoreBand.STRONG -> it.success
        ScoreBand.FAIR -> it.accentTone
        ScoreBand.LOW -> it.warning
        ScoreBand.ABSENT -> it.danger
        ScoreBand.NOT_POSTED -> MaterialTheme.colorScheme.run { Tone(outline, surfaceContainerHigh, onSurfaceVariant) }
    }
}

internal fun Double.marks(): String =
    BigDecimal.valueOf(this).setScale(2, RoundingMode.HALF_UP).stripTrailingZeros().toPlainString()

internal fun Double.percentLabel(): String = "${BigDecimal.valueOf(this).setScale(0, RoundingMode.HALF_UP).toPlainString()}%"

internal val Assessment.scoreLabel: String
    get() = if (band == ScoreBand.ABSENT) "Absent" else scored?.let { "${it.marks()} / ${max.marks()}" } ?: "Not posted"

internal val MarksCourse.isLab get() = kind == ClassKind.LAB
internal val MarksCourse.isProject get() = key.endsWith(".project")

internal val MarksCourse.toCome get() = (100.0 - maxWeighted).coerceAtLeast(0.0)
