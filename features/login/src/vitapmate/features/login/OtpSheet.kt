package vitapmate.features.login

import vitapmate.data.orNull
import androidx.compose.animation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import com.composables.icons.lucide.Minimize2
import vitapmate.observability.Log
import androidx.compose.ui.unit.*
import vitapmate.ui.NavBarSpace
import androidx.compose.foundation.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.text.style.TextAlign
import com.composables.icons.lucide.Forward
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MailCheck
import kotlinx.coroutines.launch
import vitapmate.core.Core
import vitapmate.core.otpLifetimeSecs
import vitapmate.data.AppCore
import vitapmate.observability.logAction
import vitapmate.ui.AppTheme
import vitapmate.ui.ProgressBar
import vitapmate.ui.StatusChip
import vitapmate.ui.nums
import androidx.compose.ui.platform.testTag
import vitapmate.ui.Space
import vitapmate.ui.AppSheet
import vitapmate.ui.rememberAppSheetState

/**
 * The OTP prompt as a modal bottom sheet: VTOP's message, six digit cells (a full code submits),
 * VTOP's reason when it turns a code down, the expiry countdown with Resend once it runs out,
 * Verify and "Cancel sign-in". Swiping it down, the scrim, back or the minimise button collapse it
 * into [OtpPill] (code, countdown and error kept), which reopens it; only "Cancel sign-in" runs
 * [onCancel]. It can't be collapsed while a code is being checked. With mail forwarding on, the
 * forwarded code fills in and submits by itself ([OtpChallenge.autofill]), shown as its source.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
internal fun OtpSheet(
    challenge: OtpChallenge,
    onSubmit: () -> Unit,
    onResend: () -> Unit,
    onCancel: () -> Unit,
    core: suspend () -> Core = { AppCore.await() },
) {
    val scheme = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    LaunchedEffect(challenge) { orNull { core() }?.let { challenge.countDown(it) } }
    val submit by rememberUpdatedState(onSubmit)
    LaunchedEffect(challenge, challenge.round) { orNull { core() }?.let { c -> challenge.autofill(c) { if (challenge.canSubmit) submit() } } }
    fun minimize(open: Boolean) {
        challenge.minimized = !open
        val what = if (open) "reopen_otp" else "minimize_otp"
        scope.logAction("${challenge.prefix}.$what", "ui.otp", what, mapOf("remaining_s" to "${challenge.remaining}"))
    }
    // Just above the floating nav bar, following it as it slides; at the bottom without one.
    val insets = WindowInsets.navigationBars
    AnimatedVisibility(
        challenge.minimized,
        Modifier.fillMaxSize().wrapContentSize(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = Space.lg).offset {
            val rest = insets.getBottom(this) + Space.lg.roundToPx()
            IntOffset(0, -(NavBarSpace.px + Space.md.roundToPx() - rest).coerceAtLeast(0))
        },
        enter = scaleIn(MaterialTheme.motionScheme.fastSpatialSpec()) + fadeIn(),
        exit = scaleOut() + fadeOut(),
    ) { OtpPill(challenge, { minimize(open = true) }) }
    if (challenge.minimized) return
    val sheet = rememberAppSheetState { it != SheetValue.Hidden || !challenge.submitting }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    AppSheet({ minimize(open = false) }, "otp.prompt", sheet) {
        Box(Modifier.fillMaxWidth()) {
            IconButton(
                { scope.launch { sheet.hide() }.invokeOnCompletion { minimize(open = false) } },
                Modifier.align(Alignment.TopEnd).padding(end = Space.sm).testTag("otp.minimize"),
                enabled = !challenge.submitting,
            ) { Icon(Lucide.Minimize2, "Minimise") }
        }
        // Full height, so the sheet never resizes as it reaches the top (that left it "settling" and eating taps; see SemesterSheet).
        Column(
            Modifier.fillMaxWidth().fillMaxHeight().verticalScroll(rememberScrollState()).imePadding().padding(horizontal = Space.xl).padding(bottom = Space.xl),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(Modifier.size(72.dp).background(scheme.primaryContainer, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
                Icon(Lucide.MailCheck, null, Modifier.size(32.dp), tint = scheme.onPrimaryContainer)
            }
            Spacer(Modifier.height(Space.lg))
            Text("Check your email", style = MaterialTheme.typography.headlineSmallEmphasized)
            Spacer(Modifier.height(Space.xs))
            Text(
                challenge.message,
                Modifier.testTag("otp.message"),
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            challenge.source?.let {
                StatusChip(it, AppTheme.tones.success, Modifier.padding(top = Space.sm).testTag("otp.source"), icon = Lucide.Forward)
            }
            Spacer(Modifier.height(Space.xl))
            OtpField(
                challenge.code,
                {
                    challenge.code = it
                    if (it.length == 6 && challenge.canSubmit) onSubmit()
                },
                isError = challenge.error != null,
                onDone = { if (challenge.canSubmit) onSubmit() },
                focus = focus,
                readOnly = challenge.submitting,
            )
            challenge.error?.let {
                Text(
                    it,
                    Modifier.padding(top = Space.sm).testTag("otp.error"),
                    style = MaterialTheme.typography.bodyMedium,
                    color = scheme.error,
                    textAlign = TextAlign.Center,
                )
            }
            Spacer(Modifier.height(Space.md))
            ProgressBar(challenge.remaining / otpLifetimeSecs().toFloat(), scheme.primary, Modifier.testTag("otp.timeleft"))
            Spacer(Modifier.height(Space.xs))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (challenge.remaining > 0) "Expires in ${clock(challenge.remaining)}" else "Code expired",
                    Modifier.testTag("otp.countdown"),
                    style = MaterialTheme.typography.labelLarge.nums(),
                    color = scheme.onSurfaceVariant,
                )
                TextButton(onResend, Modifier.testTag("otp.resend"), enabled = challenge.canResend) {
                    Text(if (challenge.resending) "Sending…" else "Resend code")
                }
            }
            Spacer(Modifier.height(Space.md))
            Button(
                onSubmit,
                modifier = Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("otp.submit"),
                enabled = challenge.canSubmit,
                shapes = ButtonDefaults.shapes(),
            ) {
                if (challenge.submitting) {
                    LoadingIndicator(Modifier.size(24.dp))
                    Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                    Text("Verifying…")
                } else {
                    Text("Verify")
                }
            }
            TextButton(
                { scope.launch { sheet.hide() }.invokeOnCompletion { onCancel() } },
                Modifier.padding(top = Space.xs).testTag("otp.cancel"),
                enabled = !challenge.submitting,
            ) { Text("Cancel sign-in") }
        }
    }
}

internal fun clock(seconds: Int) = "%d:%02d".format(seconds / 60, seconds % 60)
