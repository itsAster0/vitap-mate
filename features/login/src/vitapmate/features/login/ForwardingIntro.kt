package vitapmate.features.login

import vitapmate.ui.MailForwarding
import vitapmate.ui.ForwardingFeedback

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.AtSign
import com.composables.icons.lucide.CircleAlert
import com.composables.icons.lucide.Forward
import com.composables.icons.lucide.Funnel
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Smartphone
import kotlinx.coroutines.delay
import vitapmate.core.ForwardingOp
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.Space
import vitapmate.ui.proofStage

/** Mail forwarding while off: what it does, the privacy note and "Set up my address" (it joins the
 * student's address when they have one). */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun ForwardingIntro(onSetUp: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Text(
        "Gmail forwards VTOP's OTP mail to a private address, and the code fills in here by itself. About 2 minutes, once.",
        style = MaterialTheme.typography.bodyMedium,
        color = scheme.onSurfaceVariant,
    )
    Column(verticalArrangement = Arrangement.spacedBy(Space.md)) {
        Point(Lucide.AtSign, "You get your own address")
        Point(Lucide.Funnel, "A Gmail filter forwards only VTOP's OTP mail")
        Point(Lucide.Smartphone, "The code fills in while the OTP prompt is open")
    }
    Callout(Lucide.Lock, AppTheme.tones.success, "Only VTOP's OTP emails are forwarded. Each code is encrypted specifically for this phone as it arrives, so our servers can never read it.")
    Text(
        "Already set this up on another phone? This phone will reuse the same address — no Gmail changes needed.",
        style = MaterialTheme.typography.bodySmall,
        color = scheme.onSurfaceVariant,
    )
    ForwardingFeedbackNote()
    val busy = MailForwarding.busy == ForwardingOp.SETUP
    Button(if (busy) null else onSetUp, Modifier.fillMaxWidth().testTag("forwarding.setup"), prefix = if (busy) null else Lucide.Forward) {
        if (busy) LoadingIndicator(Modifier.size(20.dp))
        Text(if (busy) proofStage() else "Set up my address")
    }
}

/** How long a note ("Copied", "Nothing yet") stays in the sheet; a failure stays until the next action. */
private const val NOTE_MS = 5_000L

/** [MailForwarding.feedback] in the sheet: the toast host sits under it. Test tags `forwarding.error`, `forwarding.note`. */
@Composable
internal fun ForwardingFeedbackNote() {
    val shown = MailForwarding.feedback ?: return
    LaunchedEffect(shown) {
        if (shown !is ForwardingFeedback.Note) return@LaunchedEffect
        delay(NOTE_MS)
        if (MailForwarding.feedback === shown) MailForwarding.feedback = null
    }
    val (icon, tone, tag) = when (shown) {
        is ForwardingFeedback.Failed -> Triple(Lucide.CircleAlert, AppTheme.tones.danger, "forwarding.error")
        is ForwardingFeedback.Note -> Triple(Lucide.Info, AppTheme.tones.accentTone, "forwarding.note")
    }
    Box(Modifier.testTag(tag)) { Callout(icon, tone, "${shown.title}. ${shown.message}") }
}

@Composable
private fun Point(icon: ImageVector, text: String) {
    val lab = AppTheme.tones.lab
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.md)) {
        Box(Modifier.size(32.dp).background(lab.subtle, MaterialTheme.shapes.small), Alignment.Center) {
            Icon(icon, null, Modifier.size(16.dp), tint = lab.onSubtle)
        }
        Text(text, style = MaterialTheme.typography.bodyMedium)
    }
}
