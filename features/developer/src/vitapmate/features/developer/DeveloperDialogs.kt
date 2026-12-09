package vitapmate.features.developer

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.input.*
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import vitapmate.core.ConfigPreviewKind
import vitapmate.ui.AppDialog
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.PasswordField

enum class UpdatePreviewKind { AVAILABLE, READY, BLOCKED }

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

@Composable
internal fun UpdatePreviewDialog(
    onPreview: (UpdatePreviewKind) -> Unit,
    onPreviewConfig: (ConfigPreviewKind) -> Unit,
    onDismiss: () -> Unit,
) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text("Preview an update") },
    text = {
        Column(Modifier.verticalScroll(rememberScrollState())) {
            Text("Levels 3 and 4 are Google Play's own dialogs and show only for a real update.")
            listOf(
                "Level 2: Update runs a fake download" to UpdatePreviewKind.AVAILABLE,
                "Update ready (end of levels 2 and 3)" to UpdatePreviewKind.READY,
                "Level 5: update required" to UpdatePreviewKind.BLOCKED,
            ).forEachIndexed { i, (label, kind) ->
                Button({ onDismiss(); onPreview(kind) }, Modifier.fillMaxWidth().padding(top = if (i == 0) 12.dp else 0.dp).testTag("dev.update_preview.$i"), variant = ButtonVariant.Ghost) { Text(label) }
            }
            HorizontalDivider(Modifier.padding(vertical = 12.dp))
            Text(
                "Remote notices & kill-switches",
                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.primary,
            )
            listOf(
                "Off (real server config)" to ConfigPreviewKind.OFF,
                "Login paused" to ConfigPreviewKind.LOGIN_PAUSED,
                "VTOP notice banner" to ConfigPreviewKind.VTOP_NOTICE,
                "Attendance parser paused" to ConfigPreviewKind.ATTENDANCE_PAUSED,
                "Update available pill" to ConfigPreviewKind.UPDATE_PILL,
                "Force update gate" to ConfigPreviewKind.FORCE_UPDATE,
            ).forEachIndexed { i, (label, kind) ->
                Button(
                    { onDismiss(); onPreviewConfig(kind) },
                    Modifier.fillMaxWidth().padding(top = if (i == 0) 8.dp else 0.dp).testTag("dev.config_preview.${kind.name.lowercase()}"),
                    variant = ButtonVariant.Ghost,
                ) { Text(label) }
            }
        }
    },
    confirmButton = { Button(onDismiss, variant = ButtonVariant.Ghost) { Text("Close") } },
)
