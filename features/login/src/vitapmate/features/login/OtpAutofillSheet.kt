package vitapmate.features.login

import vitapmate.ui.OtpAutofill

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import com.composables.icons.lucide.Forward
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Mail
import vitapmate.core.OtpSource
import vitapmate.core.SettingChange
import vitapmate.data.Settings
import vitapmate.observability.Log
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.Space
import vitapmate.ui.AppSheet

/**
 * Settings → Account → OTP auto-fill: pick mail forwarding or Gmail (one at a time, see
 * [OtpAutofill]), then that one's setup ([ForwardingContent] or [GmailContent]). Test tags
 * `otp_autofill.*`, `forwarding.*`, `gmail.*`.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalComposeUiApi::class)
@Composable
fun OtpAutofillSheet(onDismiss: () -> Unit) {
    val selected = OtpAutofill.state.selected()
    // On close, the server hears of a new pick or Gmail grant, for its saved password.
    val opened = remember { OtpAutofill.serverKey() }
    DisposableEffect(Unit) { onDispose { if (OtpAutofill.serverKey() != opened) OtpAutofill.tellServer() } }
    AppSheet(onDismiss, "otp_autofill.sheet") {
        // Full height, so the sheet never resizes as it reaches the top (that left it "settling" and eating taps; see SemesterSheet).
        Column(
            Modifier.fillMaxWidth().fillMaxHeight().verticalScroll(rememberScrollState()).padding(horizontal = Space.xl).padding(bottom = Space.xl),
            verticalArrangement = Arrangement.spacedBy(Space.lg),
        ) {
            Text("OTP auto-fill", style = MaterialTheme.typography.titleLarge)
            ConnectedChoice(
                OtpSource.entries,
                selected,
                onSelect = {
                    Log.info("ui.otp_autofill", "picked ${it.name.lowercase()}")
                    Settings.set(SettingChange.OtpSource(it))
                },
                tag = "otp_autofill",
                key = { it.name.lowercase() },
                label = { if (it == OtpSource.FORWARDING) "Mail forwarding" else "Gmail" },
                modifier = Modifier.fillMaxWidth(),
                icon = { if (it == OtpSource.FORWARDING) Lucide.Forward else Lucide.Mail },
            )
            Text(
                "Only the one picked here fills in VTOP's OTP. The other keeps its setup, so switching back needs nothing redone.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            when (selected) {
                OtpSource.FORWARDING -> ForwardingContent()
                OtpSource.GMAIL -> GmailContent()
            }
        }
    }
}
