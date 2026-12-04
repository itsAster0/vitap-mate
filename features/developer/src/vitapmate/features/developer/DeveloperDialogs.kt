package vitapmate.features.developer

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.input.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import vitapmate.core.Core
import vitapmate.ui.AppDialog
import vitapmate.ui.PasswordField

/** Which in-app update surface to preview without Google Play. */
enum class UpdatePreviewKind { AVAILABLE, READY, BLOCKED }

/** Username and password for [DevAction.SetAccount]; the password is never saved in instance state. */
@Composable
internal fun CredentialsDialog(onDismiss: () -> Unit, onSave: (String, String) -> Unit) {
    val username = rememberTextFieldState()
    var password by remember { mutableStateOf("") }
    val ok = username.text.isNotBlank() && password.isNotEmpty()
    AppDialog(
        onDismiss,
        "Set credentials",
        "Save",
        {
            onSave(username.text.toString().trim(), password)
            onDismiss()
        },
        confirmEnabled = ok,
        confirmTag = "dev.account.save",
    ) {
        OutlinedTextField(username, Modifier.testTag("dev.account.username"), label = { Text("Username") }, lineLimits = TextFieldLineLimits.SingleLine)
        PasswordField(password, { password = it }, "Password", "dev.account.password", Modifier.padding(top = 12.dp))
    }
}

/** The update screens to preview without Play; each closes the dialog. */
@Composable
internal fun UpdatePreviewDialog(onPreview: (UpdatePreviewKind) -> Unit, onDismiss: () -> Unit) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text("Preview an update") },
    text = {
        Column {
            Text("Levels 3 and 4 are Google Play's own dialogs and show only for a real update.")
            listOf(
                "Level 2: Update runs a fake download" to UpdatePreviewKind.AVAILABLE,
                "Update ready (end of levels 2 and 3)" to UpdatePreviewKind.READY,
                "Level 5: update required" to UpdatePreviewKind.BLOCKED,
            ).forEachIndexed { i, (label, kind) ->
                TextButton({ onDismiss(); onPreview(kind) }, Modifier.fillMaxWidth().padding(top = if (i == 0) 12.dp else 0.dp).testTag("dev.update_preview.$i")) { Text(label) }
            }
        }
    },
    confirmButton = { TextButton(onDismiss) { Text("Close") } },
)
