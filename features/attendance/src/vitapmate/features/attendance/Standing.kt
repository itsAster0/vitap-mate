package vitapmate.features.attendance

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import kotlin.math.roundToInt
import vitapmate.core.AttendanceCourse
import vitapmate.core.ClassKind
import vitapmate.core.attendanceThreshold
import vitapmate.ui.AppTheme
import vitapmate.ui.Tone

internal enum class Standing {
    NoClasses,
    Debarred,
    Below,
    Edge,
    Safe;

    val label: String
        get() = when (this) {
            NoClasses -> "No classes yet"
            Debarred -> "Debarred"
            Below -> "Below ${attendanceThreshold()}%"
            Edge -> "On the line"
            Safe -> "Safe"
        }
}

internal val AttendanceCourse.standing: Standing
    get() = when {
        debarred -> Standing.Debarred
        total == 0 -> Standing.NoClasses
        !safe -> Standing.Below
        canSkip == 0 -> Standing.Edge
        else -> Standing.Safe
    }

@Composable
internal fun Standing.tone(): Tone = AppTheme.tones.let {
    when (this) {
        Standing.NoClasses -> MaterialTheme.colorScheme.run { Tone(outline, surfaceContainerHigh, onSurfaceVariant) }
        Standing.Debarred, Standing.Below -> it.danger
        Standing.Edge -> it.warning
        Standing.Safe -> it.success
    }
}

internal val AttendanceCourse.isLab get() = kind == ClassKind.LAB

internal val AttendanceCourse.percentLabel get() = if (total == 0) "–" else "${percent.roundToInt()}%"

internal val AttendanceCourse.reportedPercentLabel get() = reportedPercent?.let { "${it.roundToInt()}%" } ?: "–"

internal val AttendanceCourse.verbatimDebar get() = rawDebarStatus.ifBlank { null }

internal fun AttendanceCourse.advice(showSkip: Boolean): String? = when {
    total == 0 -> null
    !safe -> advice
    !showSkip -> null
    else -> advice
}

internal fun AttendanceCourse.labs(n: Int) = if (!isLab) "" else if (n == 1) " lab" else " labs"
