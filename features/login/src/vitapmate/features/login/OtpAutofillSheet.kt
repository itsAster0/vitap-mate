package vitapmate.features.login

import vitapmate.ui.OtpAutofill

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Forward
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Mail
import com.composables.icons.lucide.Sparkles
import vitapmate.core.OtpSource
import vitapmate.core.SettingChange
import vitapmate.data.AppStore
import vitapmate.data.Settings
import vitapmate.data.demo
import vitapmate.observability.Log
import vitapmate.ui.AppSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.InviteOnlyView
import vitapmate.ui.Space

private val OTP_OPTIONS = listOf(OtpSource.GMAIL, OtpSource.FORWARDING)

@OptIn(ExperimentalMaterial3Api::class, ExperimentalComposeUiApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun OtpAutofillSheet(onDismiss: () -> Unit) {
    val features = AppStore.view.features
    val showForwardingOption = !AppStore.view.account.demo && features.serverConfigured
    val forwardingEnabled = features.mailForwarding
    val connectedAppsEnabled = features.connectedApps
    var previewTab by remember { mutableStateOf(OtpSource.GMAIL) }
    val selected = when {
        !showForwardingOption -> OtpSource.GMAIL
        forwardingEnabled -> OtpAutofill.state.selected()
        else -> previewTab
    }
    val tones = AppTheme.tones
    // On close, the server hears of a new pick or Gmail grant, for its saved password.
    val opened = remember { OtpAutofill.serverKey() }
    DisposableEffect(connectedAppsEnabled) {
        onDispose {
            if (connectedAppsEnabled && OtpAutofill.serverKey() != opened) OtpAutofill.tellServer()
        }
    }
    val forwardingInviteOnly = selected == OtpSource.FORWARDING && !forwardingEnabled
    AppSheet(onDismiss, "otp_autofill.sheet") {
        // Full height, so the sheet never resizes as it reaches the top (that left it "settling" and eating taps; see SemesterSheet).
        Column(
            Modifier
                .fillMaxWidth()
                .fillMaxHeight()
                .then(if (forwardingInviteOnly) Modifier else Modifier.verticalScroll(rememberScrollState()))
                .padding(horizontal = Space.xl)
                .padding(bottom = Space.xl),
            verticalArrangement = Arrangement.spacedBy(Space.lg),
        ) {
            Text("OTP auto-fill", style = MaterialTheme.typography.titleLarge)
            if (showForwardingOption) {
                Box(Modifier.fillMaxWidth()) {
                    ConnectedChoice(
                        OTP_OPTIONS,
                        selected,
                        onSelect = {
                            Log.info("ui.otp_autofill", "picked ${it.name.lowercase()}")
                            if (forwardingEnabled) {
                                Settings.set(SettingChange.OtpSource(it))
                            } else {
                                previewTab = it
                            }
                        },
                        tag = "otp_autofill",
                        key = { it.name.lowercase() },
                        label = { if (it == OtpSource.FORWARDING) "Mail forwarding" else "Gmail" },
                        modifier = Modifier.fillMaxWidth().padding(top = 11.dp),
                        icon = { if (it == OtpSource.FORWARDING) Lucide.Forward else Lucide.Mail },
                    )
                    Box(Modifier.fillMaxWidth(0.5f), Alignment.TopCenter) {
                        Row(
                            Modifier
                                .border(2.dp, MaterialTheme.colorScheme.surfaceContainerLow, AppTheme.shapes.pill)
                                .padding(2.dp)
                                .background(tones.accent, AppTheme.shapes.pill)
                                .padding(horizontal = 8.dp, vertical = 2.dp)
                                .testTag("otp_autofill.recommended"),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(Lucide.Sparkles, null, Modifier.size(11.dp), tint = tones.onAccent)
                            Text(
                                "Recommended",
                                style = MaterialTheme.typography.labelSmallEmphasized,
                                color = tones.onAccent,
                                maxLines = 1,
                            )
                        }
                    }
                }
                if (forwardingEnabled) {
                    Text(
                        "Only the selected option fills in VTOP OTPs. Your other setup stays saved if you switch back.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            when (selected) {
                OtpSource.FORWARDING -> if (forwardingEnabled) ForwardingContent() else InviteOnlyView(Modifier.weight(1f), fillHeight = true)
                OtpSource.GMAIL -> GmailContent()
            }
        }
    }
}
