package vitapmate.ui

import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp

@Composable
fun TextDialog(
    title: String,
    note: String,
    current: String,
    number: Boolean,
    check: (String) -> Boolean,
    onDismiss: () -> Unit,
    onDefault: (() -> Unit)? = null,
    confirmLabel: String = "Save",
    onSave: (String) -> Unit,
) {
    val text = rememberTextFieldState(current)
    val value = text.text.toString()
    AppDialog(
        onDismiss,
        title,
        confirmLabel,
        {
            onSave(value.trim())
            onDismiss()
        },
        confirmEnabled = check(value),
        confirmTag = "dev.edit.save",
        extra = {
            if (onDefault != null) {
                TextButton({
                    onDefault()
                    onDismiss()
                }, Modifier.testTag("dev.edit.default")) { Text("Default") }
            }
        },
    ) {
        Text(note)
        OutlinedTextField(
            text,
            Modifier.padding(top = 12.dp).testTag("dev.edit.field"),
            isError = !check(value),
            keyboardOptions = KeyboardOptions(keyboardType = if (number) KeyboardType.Number else KeyboardType.Uri),
            lineLimits = TextFieldLineLimits.SingleLine,
        )
    }
}
