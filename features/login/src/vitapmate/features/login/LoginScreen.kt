package vitapmate.features.login

import vitapmate.data.orNull
import vitapmate.ui.rememberHaptics
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import com.composables.icons.lucide.CalendarDays
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Info
import vitapmate.ui.AppTheme
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.focus.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.GraduationCap
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.User
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.CoreError
import vitapmate.core.Core
import vitapmate.core.SignIn
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.Problem
import vitapmate.data.attempt
import vitapmate.data.problemOf
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.platform.Platform
import vitapmate.core.ClientNotice
import vitapmate.data.AppStore
import vitapmate.ui.Button
import vitapmate.ui.ClientNoticeBanner
import vitapmate.ui.ClientNoticeSheet
import vitapmate.ui.LocalOpenNotice
import vitapmate.ui.LocalOpenUpdateUrl
import vitapmate.ui.LoginPausedCard
import vitapmate.ui.noticeById
import vitapmate.ui.pausedFor
import vitapmate.ui.PasswordField
import vitapmate.ui.ProblemBanner
import vitapmate.ui.Space

internal sealed interface LoginPhase {
    data object Form : LoginPhase

    data object Rejected : LoginPhase

    data class Failed(val problem: Problem) : LoginPhase

    data object SigningIn : LoginPhase

    data class Otp(val challenge: OtpChallenge) : LoginPhase
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun LoginScreen(core: suspend () -> Core = { AppCore.await() }, onSignedIn: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val cardColor = AppTheme.colors.card
    val scope = rememberCoroutineScope()
    val focusManager = LocalFocusManager.current
    val passwordFocus = remember { FocusRequester() }
    var username by rememberSaveable { mutableStateOf("") }
    // Not saveable: the password never goes into the saved instance state.
    var password by remember { mutableStateOf("") }
    var usernameError by remember { mutableStateOf<String?>(null) }
    var passwordError by remember { mutableStateOf<String?>(null) }
    var phase by remember { mutableStateOf<LoginPhase>(LoginPhase.Form) }
    val signingIn = phase == LoginPhase.SigningIn
    val rejected = phase == LoginPhase.Rejected
    val problem = (phase as? LoginPhase.Failed)?.problem
    val passwordMessage = passwordError ?: "VTOP didn't accept this username and password".takeIf { rejected }
    val edited = { if (rejected) phase = LoginPhase.Form }
    val haptics = rememberHaptics()
    val config = AppStore.view.clientConfig
    val loginPaused = config.pausedFor("vtop_login")
    val topNotice = config.notices.firstOrNull()
    var checkingConfig by remember { mutableStateOf(false) }
    // Shown here when the shell gives no notice sheet (LocalOpenNotice).
    var sheetNotice by remember { mutableStateOf<ClientNotice?>(null) }
    val openNoticeLocal = LocalOpenNotice.current
    val openNotice: (ClientNotice) -> Unit = { openNoticeLocal?.invoke(it) ?: run { sheetNotice = it } }
    val openUpdateLocal = LocalOpenUpdateUrl.current
    val openUrl: (String) -> Unit = { url -> openUpdateLocal?.invoke(url) ?: Platform.actions.openUrl(url) }
    val openVtop = { Platform.actions.openUrl(VTOP_URL); Unit }
    var picked by remember { mutableStateOf<Pair<String, String>?>(null) }
    var offered by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (offered || username.isNotEmpty()) return@LaunchedEffect
        offered = true
        Platform.passwords.pick()?.let { (id, pass) ->
            if (username.isNotEmpty() || password.isNotEmpty()) return@let
            username = id
            password = pass
            picked = id to pass
        }
    }

    fun signedIn() {
        val typed = username.trim() to password
        if (typed != picked) Platform.passwords.offerSave(typed.first, typed.second)
        onSignedIn()
    }

    // The demo account never reaches VTOP, so a paused sign-in doesn't stop it.
    fun submit(demo: Boolean = false) {
        if (loginPaused != null && !demo) return
        when (val p = phase) {
            LoginPhase.SigningIn -> return
            // A collapsed OTP prompt is still this sign-in: open it again instead of starting over.
            is LoginPhase.Otp -> {
                p.challenge.minimized = false
                return
            }
            LoginPhase.Form, LoginPhase.Rejected, is LoginPhase.Failed -> {}
        }
        usernameError = "Enter your VTOP username".takeIf { username.isBlank() }
        passwordError = "Enter your VTOP password".takeIf { password.isEmpty() }
        if (usernameError != null || passwordError != null) {
            Log.info("ui.login", "form incomplete", fields = mapOf("username" to "${username.isNotBlank()}", "password" to "${password.isNotEmpty()}"))
            return
        }
        focusManager.clearFocus()
        phase = LoginPhase.SigningIn
        scope.launch {
            var flowId = ""
            val next = attempt {
                flow("login.sign_in") { id ->
                    flowId = id
                    withContext(Dispatchers.IO) { core().signIn(id, username.trim(), password) }
                }
            }.fold(
                { result ->
                    when (result) {
                        is SignIn.Done -> LoginPhase.Form.also { signedIn() }
                        is SignIn.NeedsOtp -> LoginPhase.Otp(OtpChallenge(result.message, result.issuedAt.toLong(), "login", "ui.login"))
                    }
                },
                { e ->
                    when (e) {
                        is CoreError.InvalidCredentials -> LoginPhase.Rejected
                        // VTOP's OTP error always carries when it mailed the code.
                        is CoreError.OtpRequired -> e.issuedAt?.let { LoginPhase.Otp(OtpChallenge(e.reason, it.toLong(), "login", "ui.login")) } ?: LoginPhase.Failed(problemOf(e, flowId))
                        else -> LoginPhase.Failed(problemOf(e, flowId))
                    }
                },
            )
            phase = next
            Log.info("ui.login", "sign-in result", flowId, mapOf("otp" to "${next is LoginPhase.Otp}", "rejected" to "${next == LoginPhase.Rejected}", "problem" to "${(next as? LoginPhase.Failed)?.problem?.kind}"))
        }
    }

    val tones = AppTheme.tones
    val fieldColors = OutlinedTextFieldDefaults.colors(
        unfocusedBorderColor = Color.Transparent,
        disabledBorderColor = Color.Transparent,
        errorBorderColor = Color.Transparent,
        disabledContainerColor = Color.Transparent,
    )
    val circle = @Composable { icon: ImageVector, error: Boolean ->
        Box(Modifier.size(42.dp).background(if (error) tones.danger.subtle else scheme.secondaryContainer, CircleShape), Alignment.Center) {
            Icon(icon, null, Modifier.size(20.dp), tint = if (error) tones.danger.base else scheme.onSecondaryContainer)
        }
    }
    val segment = ListItemDefaults.segmentedShapes(1, 3).shape
    fun segmentModifier(error: Boolean) = Modifier.fillMaxWidth().heightIn(min = 68.dp).clip(segment).background(cardColor)
        .then(if (error) Modifier.border(2.dp, scheme.error, segment) else Modifier)

    BoxWithConstraints(Modifier.fillMaxSize().background(scheme.background).imePadding().testTag("screen.login")) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).fillMaxWidth().heightIn(min = maxHeight).systemBarsPadding()
                .padding(horizontal = Space.xl, vertical = Space.xxl),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Column(Modifier.widthIn(max = 420.dp).fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.size(width = 148.dp, height = 104.dp)) {
                    Box(Modifier.align(Alignment.Center).size(88.dp).background(scheme.primaryContainer, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
                        Icon(Lucide.GraduationCap, null, Modifier.size(40.dp), tint = scheme.onPrimaryContainer)
                    }
                    Box(Modifier.align(Alignment.BottomStart).size(44.dp).background(tones.accentTone.subtle, MaterialShapes.Cookie6Sided.toShape()), Alignment.Center) {
                        Icon(Lucide.CalendarDays, null, Modifier.size(20.dp), tint = tones.accentTone.base)
                    }
                    Box(Modifier.align(Alignment.TopEnd).size(40.dp).background(tones.success.subtle, MaterialShapes.Cookie4Sided.toShape()), Alignment.Center) {
                        Icon(Lucide.Check, null, Modifier.size(18.dp), tint = tones.success.base)
                    }
                }
                Spacer(Modifier.height(Space.xl))
                Text("Vitap Mate", style = MaterialTheme.typography.headlineLargeEmphasized)
                Spacer(Modifier.height(Space.sm))
                Text(
                    "Your timetable, attendance and marks from VTOP, on your phone. Sign in with your VTOP account.",
                    style = MaterialTheme.typography.bodyLarge,
                    color = scheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(Space.xl))
                if (loginPaused != null) {
                    LoginPausedCard(
                        loginPaused,
                        config,
                        onUpdate = { (loginPaused.updateUrl ?: config.update?.updateUrl)?.takeIf { it.isNotBlank() }?.let(openUrl) },
                        onReadNote = loginPaused.noticeId?.let(config::noticeById)?.let { n -> { openNotice(n) } },
                        onCheckAgain = {
                            if (!checkingConfig) scope.launch {
                                checkingConfig = true
                                // Offline or server down: the card stays as it was.
                                attempt { flow("config.refresh") { id -> withContext(Dispatchers.IO) { core().refreshClientConfig(id) } } }
                                checkingConfig = false
                            }
                        },
                        modifier = Modifier.padding(bottom = Space.lg),
                        checking = checkingConfig,
                    )
                } else if (topNotice != null) {
                    val noticeUpdate = config.update?.updateUrl?.takeIf { it.isNotBlank() && topNotice.belowBuild != null }
                    ClientNoticeBanner(
                        topNotice,
                        onDetails = { openNotice(topNotice) },
                        onDismiss = if (topNotice.dismissible) ({
                            scope.launch {
                                // Not dismissed (signed out of Core meanwhile): logged by flow(); it shows again.
                                attempt { flow("notice.dismiss") { id -> withContext(Dispatchers.IO) { core().dismissNotice(id, topNotice.id, topNotice.revision) } } }
                            }
                        }) else null,
                        modifier = Modifier.padding(bottom = Space.lg),
                        onUpdate = noticeUpdate?.let { url -> { openUrl(url) } },
                    )
                }
                AnimatedVisibility(problem != null) {
                    problem?.let {
                        ProblemBanner(it, { phase = LoginPhase.Form }, Modifier.padding(bottom = Space.lg), onRetry = { submit() }, onSignIn = null)
                    }
                }
                Column(Modifier.clip(MaterialTheme.shapes.extraLarge), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                Box(segmentModifier(usernameError != null || rejected), Alignment.CenterStart) {
                OutlinedTextField(
                    vitapmate.ui.rememberSyncedTextFieldState(username) {
                        username = it
                        usernameError = null
                        edited()
                    },
                    Modifier.fillMaxWidth().padding(4.dp).testTag("login.username").semantics { contentType = ContentType.Username },
                    enabled = !signingIn && loginPaused == null,
                    label = { Text("Username") },
                    leadingIcon = { circle(Lucide.User, usernameError != null || rejected) },
                    supportingText = usernameError?.let { { Text(it, Modifier.testTag("login.username.error")) } },
                    isError = usernameError != null || rejected,
                    keyboardOptions = KeyboardOptions(
                        capitalization = KeyboardCapitalization.None,
                        autoCorrectEnabled = false,
                        keyboardType = KeyboardType.Ascii,
                        imeAction = ImeAction.Next,
                    ),
                    onKeyboardAction = { passwordFocus.requestFocus() },
                    lineLimits = TextFieldLineLimits.SingleLine,
                    shape = MaterialTheme.shapes.large,
                    colors = fieldColors,
                )
                }
                Box(segmentModifier(passwordMessage != null), Alignment.CenterStart) {
                PasswordField(
                    password,
                    {
                        password = it
                        passwordError = null
                        edited()
                    },
                    "Password",
                    "login.password",
                    Modifier.fillMaxWidth().padding(4.dp).focusRequester(passwordFocus),
                    enabled = !signingIn && loginPaused == null,
                    isError = passwordMessage != null,
                    leadingIcon = { circle(Lucide.Lock, passwordMessage != null) },
                    supportingText = passwordMessage?.let { { Text(it, Modifier.testTag("login.password.error")) } },
                    onKeyboardAction = { submit() },
                    shape = MaterialTheme.shapes.large,
                    colors = fieldColors,
                )
                }
                }
                Spacer(Modifier.height(Space.xl))
                Button(
                    if (signingIn || loginPaused != null) null else ({ submit() }),
                    Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("login.submit"),
                ) {
                    if (signingIn) {
                        LoadingIndicator(Modifier.size(24.dp).testTag("login.loading"))
                        Text("Signing in…", style = MaterialTheme.typography.titleSmall)
                    } else {
                        Text(if (loginPaused != null) "Sign-in paused" else "Sign in", style = MaterialTheme.typography.titleSmall)
                    }
                }
                if (loginPaused != null) {
                    Row(Modifier.fillMaxWidth().padding(top = Space.xs), horizontalArrangement = Arrangement.SpaceEvenly) {
                        TextButton(
                            {
                                username = DEMO_USERNAME
                                password = DEMO_PASSWORD
                                submit(demo = true)
                            },
                            Modifier.testTag("login.paused.demo"),
                            enabled = !signingIn,
                        ) { Text("Try demo account") }
                        TextButton(openVtop, Modifier.testTag("login.paused.vtop")) { Text("Open VTOP in browser") }
                    }
                }
                Spacer(Modifier.height(Space.lg))
                Row(
                    Modifier.fillMaxWidth().background(scheme.surfaceContainerHighest, MaterialTheme.shapes.large).padding(Space.md),
                    horizontalArrangement = Arrangement.spacedBy(Space.sm),
                ) {
                    Icon(Lucide.Info, null, Modifier.size(18.dp), tint = scheme.onSurfaceVariant)
                    Text(
                        "Trouble signing in? Check that you can sign in on the VTOP website, then try again here.",
                        style = MaterialTheme.typography.bodySmall,
                        color = scheme.onSurfaceVariant,
                    )
                }
            }
        }
    }

    sheetNotice?.let { n ->
        ClientNoticeSheet(n, config, onDismiss = { sheetNotice = null }, onUpdate = openUrl, onOpenVtop = openVtop)
    }

    (phase as? LoginPhase.Otp)?.challenge?.let { challenge ->
        OtpSheet(
            challenge,
            onSubmit = {
                scope.launch {
                    attempt { challenge.submit(core()) }.fold(
                        { done ->
                            if (done) {
                                haptics.confirm()
                                phase = LoginPhase.Form
                                signedIn()
                            } else if (challenge.error != null) {
                                haptics.reject()
                            }
                        },
                        // The sign-in can't go on (session gone, VTOP changed): start again from the form.
                        { e -> phase = LoginPhase.Failed(problemOf(e, challenge.lastFlow)) },
                    )
                }
            },
            onResend = { scope.launch { orNull { core() }?.let { challenge.resend(it) } } },
            onCancel = {
                phase = LoginPhase.Form
                AppScope.launch {
                    // Signed out meanwhile or nothing pending: logged by flow().
                    attempt { flow("login.cancel_otp") { id -> withContext(Dispatchers.IO) { core().cancelOtp(id) } } }
                }
            },
            core = core,
        )
    }
}

private const val VTOP_URL = "https://vtop.vitap.ac.in"

// The demo account (vmate-core/src/demo.rs): canned data, never VTOP.
private const val DEMO_USERNAME = "DEMO2026"
private const val DEMO_PASSWORD = "vitapmate-demo"
