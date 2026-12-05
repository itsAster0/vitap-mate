package vitapmate.features.marks

import java.math.BigDecimal
import java.math.RoundingMode
import vitapmate.core.Assessment
import vitapmate.core.ClassKind
import vitapmate.core.MarksCourse
import vitapmate.core.ScoreBand

internal fun Double.marks(): String =
    BigDecimal.valueOf(this).setScale(2, RoundingMode.HALF_UP).stripTrailingZeros().toPlainString()

internal fun Double.percentLabel(): String = "${BigDecimal.valueOf(this).setScale(0, RoundingMode.HALF_UP).toPlainString()}%"

internal val Assessment.scoreLabel: String
    get() = if (band == ScoreBand.ABSENT) "Absent" else scored?.let { "${it.marks()} / ${max.marks()}" } ?: "Not posted"

internal val MarksCourse.isLab get() = kind == ClassKind.LAB

internal val MarksCourse.toCome get() = (100.0 - maxWeighted).coerceAtLeast(0.0)
