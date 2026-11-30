package vitapmate.features.login

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.ShieldCheck
import vitapmate.ui.Space
import vitapmate.ui.nums

/** The collapsed OTP prompt: "OTP · 2:41", or "OTP expired · Resend"; tapping it reopens the sheet. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun OtpPill(challenge: OtpChallenge, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Surface(onClick, modifier.testTag("otp.reopen"), shape = CircleShape, color = scheme.surfaceContainerHigh, contentColor = scheme.primary, shadowElevation = 6.dp) {
        Row(Modifier.padding(horizontal = Space.lg, vertical = Space.md), verticalAlignment = Alignment.CenterVertically) {
            Icon(Lucide.ShieldCheck, null, Modifier.size(18.dp))
            Spacer(Modifier.width(Space.sm))
            Text(
                when {
                    challenge.remaining > 0 -> "OTP · ${clock(challenge.remaining)}"
                    challenge.resending -> "OTP · Resending…"
                    else -> "OTP expired · Resend"
                },
                style = MaterialTheme.typography.labelLargeEmphasized.nums(),
            )
        }
    }
}
