package vitapmate.ui

import androidx.compose.runtime.Composable

@Composable
fun OutcomeChip(outcome: String?) {
    StatusChip(outcome ?: "running", outcomeTone(outcome))
}

@Composable
fun outcomeTone(outcome: String?): Tone {
    val p = AppTheme.palette
    return when (outcome) {
        null -> p.accentTone
        "ok" -> p.success
        "cancelled" -> p.warning
        else -> p.danger
    }
}
