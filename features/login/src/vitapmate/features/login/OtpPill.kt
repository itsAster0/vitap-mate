package vitapmate.features.login

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.material3.IconButton as M3IconButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MailCheck
import com.composables.icons.lucide.X
import vitapmate.core.otpLifetimeSecs
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ProgressBar
import vitapmate.ui.Space
import vitapmate.ui.nums
import vitapmate.ui.system.SurfaceRole

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun OtpPill(
    challenge: OtpChallenge,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onDismiss: (() -> Unit)? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val design = AppTheme.design
    val expired = challenge.remaining == 0 && !challenge.resending
    val badgeTone = if (expired) tones.danger else tones.accentTone
    val title = when {
        challenge.remaining > 0 && challenge.source != null -> "OTP · ${clock(challenge.remaining)}"
        challenge.remaining > 0 -> "VTOP code sent · ${clock(challenge.remaining)}"
        challenge.resending -> "Sending new code…"
        else -> "Code expired"
    }
    val subtitle = challenge.source ?: when {
        challenge.remaining > 0 -> "Tap Enter when ready"
        challenge.resending -> "Check your inbox shortly"
        else -> "Tap to request a new code"
    }
    design.surface.Container(
        role = SurfaceRole.Toast,
        modifier = modifier
            .padding(horizontal = Space.page)
            .widthIn(max = 560.dp)
            .fillMaxWidth()
            .testTag("otp.pill"),
        shape = design.surface.containerShape(SurfaceRole.Toast, design.shapes.pill),
        fill = scheme.surfaceContainerHigh,
        borderColor = null,
        onClick = onClick,
        padding = PaddingValues(
            start = Space.sm,
            end = if (onDismiss != null) Space.xs else Space.sm,
            top = 6.dp,
            bottom = 4.dp,
        ),
    ) {
        Column {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier
                        .size(36.dp)
                        .background(badgeTone.subtle, MaterialShapes.Cookie9Sided.toShape()),
                    Alignment.Center,
                ) {
                    Icon(Lucide.MailCheck, null, Modifier.size(18.dp), tint = badgeTone.onSubtle)
                }
                Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
                    Text(
                        title,
                        style = MaterialTheme.typography.labelLargeEmphasized.nums(),
                        color = scheme.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = scheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Button(
                    onClick,
                    Modifier.testTag("otp.reopen"),
                    size = ButtonSize.Sm,
                ) { Text(if (expired) "Resend" else "Enter", maxLines = 1) }
                onDismiss?.let { dismiss ->
                    M3IconButton(dismiss, Modifier.size(36.dp).testTag("otp.pill.dismiss")) {
                        Icon(Lucide.X, "Pause verification", Modifier.size(16.dp), tint = scheme.onSurfaceVariant)
                    }
                }
            }
            if (challenge.remaining > 0) {
                Spacer(Modifier.height(4.dp))
                ProgressBar(
                    challenge.remaining / otpLifetimeSecs().toFloat(),
                    tones.accent,
                    Modifier.padding(horizontal = Space.md),
                    height = 2.5.dp,
                )
            }
        }
    }
}
