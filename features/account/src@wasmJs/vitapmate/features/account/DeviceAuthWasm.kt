package vitapmate.features.account

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.ShieldCheck
import vitapmate.observability.Log
import vitapmate.ui.AppDialog

/**
 * Web [DeviceAuth]: a page can't reach the phone's or computer's screen lock (WebAuthn would need a
 * passkey registered first), so the student confirms in a dialog instead. Like a device with no
 * screen lock on Android or iOS, this only guards against a stray tap, not against someone else.
 */
@Composable
internal actual fun rememberDeviceAuthPlatform(): DeviceAuth {
    var pending by remember { mutableStateOf<Pending?>(null) }
    pending?.let { asked ->
        AppDialog(
            onDismiss = {
                Log.info("ui.device_auth", "not passed", fields = mapOf("code" to "dismissed"))
                pending = null
            },
            title = asked.title,
            confirm = "Continue",
            onConfirm = {
                pending = null
                Log.info("ui.device_auth", "passed")
                asked.onPassed()
            },
            icon = Lucide.ShieldCheck,
            confirmTag = "device_auth.confirm",
            dismissTag = "device_auth.dismiss",
        ) {
            Text(
                "This browser can't check your fingerprint or screen lock. Continue only if this is your device.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    return remember { DeviceAuth { title, onPassed -> pending = Pending(title, onPassed) } }
}

private class Pending(val title: String, val onPassed: () -> Unit)
