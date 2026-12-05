package vitapmate.ui

import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import vitapmate.data.DAY_MS

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DayPicker(day: Int, range: IntRange, onDismiss: () -> Unit, modifier: Modifier = Modifier, setButton: Modifier? = null, onPick: (Int) -> Unit) {
    val state = rememberDatePickerState(
        initialSelectedDateMillis = day.coerceIn(range) * DAY_MS,
        yearRange = formatDay(range.first, "yyyy").toInt()..formatDay(range.last, "yyyy").toInt(),
        selectableDates = object : SelectableDates {
            override fun isSelectableDate(utcTimeMillis: Long) = (utcTimeMillis / DAY_MS).toInt() in range
        },
    )
    if (setButton == null) {
        LaunchedEffect(state) {
            snapshotFlow { state.selectedDateMillis }.collect { ms ->
                if (ms != null && (ms / DAY_MS).toInt() != day) onPick((ms / DAY_MS).toInt())
            }
        }
    }
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            if (setButton != null) {
                TextButton({ state.selectedDateMillis?.let { onPick((it / DAY_MS).toInt()) } ?: onDismiss() }, setButton) { Text("Set") }
            }
        },
        modifier = modifier,
        dismissButton = { TextButton(onDismiss) { Text("Cancel") } },
    ) { DatePicker(state, showModeToggle = false) }
}
