package vitapmate.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import vitapmate.core.ScoreBand

@Composable
fun ScoreBand.tone(): Tone = AppTheme.tones.let {
    when (this) {
        ScoreBand.STRONG -> it.success
        ScoreBand.FAIR -> it.accentTone
        ScoreBand.LOW -> it.warning
        ScoreBand.ABSENT -> it.danger
        ScoreBand.NOT_POSTED -> MaterialTheme.colorScheme.run { Tone(outline, surfaceContainerHigh, onSurfaceVariant) }
    }
}
