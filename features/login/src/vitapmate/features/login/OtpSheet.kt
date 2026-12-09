package vitapmate.features.login

import vitapmate.data.orNull
import androidx.compose.animation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import com.composables.icons.lucide.Minimize2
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
import vitapmate.ui.AppSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.BottomDockState
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.IconAction
import vitapmate.ui.ProgressBar
import vitapmate.ui.Space
import vitapmate.ui.StatusChip
import vitapmate.ui.nums
import vitapmate.ui.rememberAppSheetState
import vitapmate.ui.system.IconActionKind
import androidx.compose.ui.platform.testTag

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
    // Toasts and the update pill yield to the ticking pill instead of covering it.
    DisposableEffect(challenge.minimized) {
        BottomDockState.otpVisible = challenge.minimized
        onDispose { BottomDockState.otpVisible = false }
    }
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
            IconAction(
                Lucide.Minimize2,
                if (challenge.submitting) null else {
                    { scope.launch { sheet.hide() }.invokeOnCompletion { minimize(open = false) } }
                },
                "Minimise",
                Modifier.align(Alignment.TopEnd).padding(end = Space.sm).testTag("otp.minimize"),
                kind = IconActionKind.Plain,
            )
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
                { challenge.code = it },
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
                    color = AppTheme.tones.danger.base,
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
                Button(
                    if (challenge.canResend) onResend else null,
                    Modifier.testTag("otp.resend"),
                    variant = ButtonVariant.Ghost,
                ) {
                    Text(if (challenge.resending) "Sending…" else "Resend code")
                }
            }
            Spacer(Modifier.height(Space.md))
            Button(
                if (challenge.canSubmit) onSubmit else null,
                Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("otp.submit"),
            ) {
                if (challenge.submitting) {
                    LoadingIndicator(Modifier.size(24.dp))
                    Text("Verifying…")
                } else {
                    Text("Verify")
                }
            }
            Button(
                if (challenge.submitting) null else {
                    { scope.launch { sheet.hide() }.invokeOnCompletion { onCancel() } }
                },
                Modifier.padding(top = Space.xs).testTag("otp.cancel"),
                variant = ButtonVariant.Ghost,
            ) { Text("Cancel sign-in") }
        }
    }
}

internal fun clock(seconds: Int) = "${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}"
