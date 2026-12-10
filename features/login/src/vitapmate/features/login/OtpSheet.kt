package vitapmate.features.login

import vitapmate.data.orNull
import androidx.compose.animation.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.ArrowRight
import com.composables.icons.lucide.Clipboard
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Forward
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MailCheck
import com.composables.icons.lucide.Minimize2
import com.composables.icons.lucide.Sparkles
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.GmailAutofill
import vitapmate.core.otpClipboardCandidate
import vitapmate.core.otpLifetimeSecs
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.Foreground
import vitapmate.data.demo
import vitapmate.observability.logAction
import vitapmate.platform.Platform
import vitapmate.ui.AppSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.BottomDockState
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.IconAction
import vitapmate.ui.LocalOpenOtpAutofill
import vitapmate.ui.NavBarSpace
import vitapmate.ui.OtpAutofill
import vitapmate.ui.ProgressBar
import vitapmate.ui.Space
import vitapmate.ui.StatusChip
import vitapmate.ui.nums
import vitapmate.ui.rememberAppSheetState
import vitapmate.ui.showToast
import vitapmate.ui.system.IconActionKind

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
internal fun OtpSheet(
    challenge: OtpChallenge,
    onSubmit: () -> Unit,
    onResend: () -> Unit,
    onCancel: () -> Unit,
    inApp: Boolean = false,
    core: suspend () -> Core = { AppCore.await() },
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val scope = rememberCoroutineScope()
    val openAutofill = LocalOpenOtpAutofill.current
    LaunchedEffect(challenge) { orNull { core() }?.let { challenge.countDown(it) } }
    val submit by rememberUpdatedState(onSubmit)
    LaunchedEffect(challenge, challenge.round) { orNull { core() }?.let { c -> challenge.autofill(c) { if (challenge.canSubmit) submit() } } }
    fun show(next: OtpPresentation) {
        challenge.presentation = next
        val what = when (next) {
            OtpPresentation.Sheet -> "reopen_otp"
            OtpPresentation.Dock, OtpPresentation.Compact -> "minimize_otp"
        }
        scope.logAction("${challenge.prefix}.$what", "ui.otp", what, mapOf("remaining_s" to "${challenge.remaining}"))
    }
    val docked = challenge.presentation != OtpPresentation.Sheet
    // Toasts and the update pill yield to the ticking pill instead of covering it.
    DisposableEffect(docked) {
        BottomDockState.otpVisible = docked
        onDispose { BottomDockState.otpVisible = false }
    }
    val insets = WindowInsets.navigationBars
    val motion = MaterialTheme.motionScheme
    AnimatedContent(
        challenge.presentation.takeIf { it != OtpPresentation.Sheet },
        Modifier.fillMaxSize().wrapContentSize(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = Space.lg).offset {
            val rest = insets.getBottom(this) + Space.lg.roundToPx()
            IntOffset(0, -(NavBarSpace.px + Space.md.roundToPx() - rest).coerceAtLeast(0))
        },
        transitionSpec = {
            (scaleIn(motion.fastSpatialSpec()) + fadeIn()) togetherWith
                (scaleOut() + fadeOut()) using SizeTransform(clip = false)
        },
        contentAlignment = Alignment.BottomCenter,
        label = "otp_dock",
    ) { mode ->
        when (mode) {
            OtpPresentation.Dock -> OtpPill(
                challenge,
                onClick = { show(OtpPresentation.Sheet) },
                onCollapse = if (inApp && !challenge.submitting) ({ show(OtpPresentation.Compact) }) else null,
            )
            OtpPresentation.Compact -> OtpCompactPill(challenge, onClick = { show(OtpPresentation.Sheet) })
            OtpPresentation.Sheet, null -> {}
        }
    }
    if (docked) return
    val sheet = rememberAppSheetState { it != SheetValue.Hidden || !challenge.submitting }
    val focus = remember { FocusRequester() }
    var openedMail by remember(challenge) { mutableStateOf(false) }
    val initialResumes = remember(challenge) { Foreground.resumes }
    var clipboardCode by remember(challenge) { mutableStateOf<String?>(null) }
    var usedClipboard by remember(challenge) { mutableStateOf<String?>(null) }
    // Read clipboard only when returning to the app (e.g. from Gmail) so Android doesn't flash a
    // paste notice before the student has copied a code.
    LaunchedEffect(Foreground.resumes, openedMail) {
        if (Foreground.resumes == initialResumes && !openedMail) return@LaunchedEffect
        val candidate = withContext(Dispatchers.IO) { Platform.actions.readClipboardText()?.let(::otpClipboardCandidate) }
        clipboardCode = candidate?.takeIf { it != usedClipboard && it != challenge.code }
    }
    val autofillState = OtpAutofill.state
    val showAutofillNudge = inApp && !AppStore.view.account.demo && autofillState.inUse() == null && openAutofill != null
    val hideToPill: () -> Unit = {
        scope.launch { sheet.hide() }.invokeOnCompletion { show(OtpPresentation.Compact) }
    }
    val openMail: () -> Unit = {
        openedMail = true
        if (!Platform.actions.openMailApp()) {
            showToast("No email app found", "Open your college inbox to copy the code.")
        }
    }
    AppSheet({ show(OtpPresentation.Compact) }, "otp.prompt", sheet, slimHandle = true) {
        Column(
            Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .imePadding()
                .padding(horizontal = Space.xl)
                .padding(bottom = Space.xl),
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.md)) {
                Box(
                    Modifier.size(48.dp).background(tones.accentTone.subtle, MaterialShapes.Cookie9Sided.toShape()),
                    Alignment.Center,
                ) {
                    Icon(Lucide.MailCheck, null, Modifier.size(22.dp), tint = tones.accentTone.onSubtle)
                }
                Column(Modifier.weight(1f)) {
                    Text("Enter your VTOP code", style = MaterialTheme.typography.titleLargeEmphasized)
                    Text(
                        challenge.message,
                        Modifier.testTag("otp.message"),
                        style = MaterialTheme.typography.bodySmall,
                        color = scheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                IconAction(
                    Lucide.Minimize2,
                    if (challenge.submitting) null else hideToPill,
                    "Minimise",
                    Modifier.testTag("otp.minimize"),
                    kind = IconActionKind.Plain,
                )
            }
            challenge.source?.let {
                StatusChip(it, tones.success, Modifier.padding(top = Space.sm).testTag("otp.source"), icon = Lucide.Forward)
            }
            Spacer(Modifier.height(Space.lg))
            AnimatedVisibility(
                clipboardCode != null && !challenge.submitting,
                enter = expandVertically() + fadeIn(),
                exit = shrinkVertically() + fadeOut(),
            ) {
                clipboardCode?.let { candidate ->
                    Row(
                        Modifier.padding(bottom = Space.sm),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(Space.sm),
                    ) {
                        Surface(
                            onClick = {
                                challenge.code = candidate
                                usedClipboard = candidate
                                clipboardCode = null
                                if (challenge.canSubmit) onSubmit()
                            },
                            modifier = Modifier.testTag("otp.paste"),
                            shape = AppTheme.shapes.pill,
                            color = tones.accentTone.subtle,
                            contentColor = tones.accentTone.onSubtle,
                        ) {
                            Row(
                                Modifier.padding(horizontal = Space.md, vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Icon(Lucide.Clipboard, null, Modifier.size(14.dp))
                                Text("Paste ", style = MaterialTheme.typography.labelLarge)
                                Text(
                                    candidate,
                                    style = MaterialTheme.typography.labelLarge.copy(
                                        fontFamily = FontFamily.Monospace,
                                        fontWeight = FontWeight.Bold,
                                    ),
                                )
                            }
                        }
                        Text("Copied just now", style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant)
                    }
                }
            }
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
                    Modifier.fillMaxWidth().padding(top = Space.sm).testTag("otp.error"),
                    style = MaterialTheme.typography.bodySmall,
                    color = tones.danger.base,
                    textAlign = TextAlign.Center,
                )
            }
            Spacer(Modifier.height(Space.md))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Icon(Lucide.Clock, null, Modifier.size(14.dp), tint = scheme.onSurfaceVariant)
                    Text(
                        if (challenge.remaining > 0) "Code expires in ${clock(challenge.remaining)}" else "Code expired",
                        Modifier.testTag("otp.countdown"),
                        style = MaterialTheme.typography.labelMedium.nums(),
                        color = scheme.onSurfaceVariant,
                    )
                }
                Button(
                    if (challenge.canResend) onResend else null,
                    Modifier.testTag("otp.resend"),
                    variant = ButtonVariant.Ghost,
                ) {
                    Text(if (challenge.resending) "Sending…" else "Resend code")
                }
            }
            ProgressBar(challenge.remaining / otpLifetimeSecs().toFloat(), tones.accent, Modifier.testTag("otp.timeleft"), height = 4.dp)
            Spacer(Modifier.height(Space.lg))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalAlignment = Alignment.CenterVertically) {
                if (inApp) {
                    Button(
                        if (challenge.submitting) null else hideToPill,
                        Modifier.testTag("otp.not_now"),
                        variant = ButtonVariant.Outline,
                    ) { Text("Not now") }
                } else {
                    Button(
                        if (challenge.submitting) null else {
                            { scope.launch { sheet.hide() }.invokeOnCompletion { onCancel() } }
                        },
                        Modifier.testTag("otp.cancel"),
                        variant = ButtonVariant.Outline,
                    ) { Text("Cancel") }
                }
                val showOpenMail = !challenge.submitting && !challenge.canSubmit
                Button(
                    when {
                        challenge.submitting -> null
                        challenge.canSubmit -> onSubmit
                        else -> openMail
                    },
                    Modifier.weight(1f).heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("otp.submit"),
                    prefix = if (showOpenMail) Lucide.ExternalLink else null,
                ) {
                    when {
                        challenge.submitting -> {
                            LoadingIndicator(Modifier.size(22.dp))
                            Text("Verifying…")
                        }
                        challenge.canSubmit -> Text("Verify")
                        else -> Text("Open Mail")
                    }
                }
            }
            if (showAutofillNudge) {
                val reconnect = autofillState.gmail == GmailAutofill.NEEDS_RECONNECT
                Spacer(Modifier.height(Space.md))
                Surface(
                    onClick = {
                        scope.launch { sheet.hide() }.invokeOnCompletion {
                            show(OtpPresentation.Compact)
                            openAutofill()
                        }
                    },
                    modifier = Modifier.fillMaxWidth().testTag("otp.autofill_nudge"),
                    shape = RoundedCornerShape(AppTheme.shapes.cornerRadius(18.dp)),
                    color = tones.accentTone.subtle,
                ) {
                    Row(
                        Modifier.fillMaxWidth().padding(horizontal = Space.md, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(Space.md),
                    ) {
                        Box(
                            Modifier.size(32.dp).background(tones.accentTone.base, MaterialShapes.Cookie9Sided.toShape()),
                            Alignment.Center,
                        ) {
                            Icon(Lucide.Sparkles, null, Modifier.size(16.dp), tint = tones.accentTone.subtle)
                        }
                        Column(Modifier.weight(1f)) {
                            Text(
                                if (reconnect) "Gmail auto-fill needs reconnecting" else "Skip codes next time",
                                style = MaterialTheme.typography.labelLargeEmphasized,
                                color = tones.accentTone.onSubtle,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                if (reconnect) "Reconnect Gmail" else "Set up auto-fill",
                                style = MaterialTheme.typography.labelMedium,
                                color = tones.accentTone.base,
                            )
                        }
                        Icon(Lucide.ArrowRight, null, Modifier.size(16.dp), tint = tones.accentTone.base)
                    }
                }
            }
            if (inApp) {
                Button(
                    if (challenge.submitting) null else {
                        { scope.launch { sheet.hide() }.invokeOnCompletion { onCancel() } }
                    },
                    Modifier.align(Alignment.CenterHorizontally).padding(top = Space.xs).testTag("otp.cancel"),
                    variant = ButtonVariant.Ghost,
                ) { Text("Cancel sign-in") }
            }
        }
    }
}

internal fun clock(seconds: Int) = "${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}"
