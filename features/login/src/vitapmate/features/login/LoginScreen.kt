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
import kotlinx.coroutines.launch
import vitapmate.domain.CoreException
import vitapmate.core.Core
import vitapmate.domain.SignIn
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.Problem
import vitapmate.data.attempt
import vitapmate.data.SavedPasswords
import vitapmate.data.problemOf
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.PasswordField
import vitapmate.ui.ProblemBanner
import vitapmate.ui.Space

/** Where the sign-in is; one at a time. */
internal sealed interface LoginPhase {
    data object Form : LoginPhase

    /** The form, with VTOP's no to this username and password on the fields. */
    data object Rejected : LoginPhase

    /** The form, with [problem] (offline, VTOP down, anything unexpected) in the banner. */
    data class Failed(val problem: Problem) : LoginPhase

    data object SigningIn : LoginPhase

    /** VTOP asked for the emailed code: [challenge]'s sheet is up (or collapsed). */
    data class Otp(val challenge: OtpChallenge) : LoginPhase
}

/**
 * Sign-in: VTOP username and password, then the emailed security OTP in a sheet when VTOP asks.
 * Wrong credentials show on the fields; offline, VTOP down and anything unexpected show in a
 * banner with "Try again" and "Details" (the flow in the Inspector). [onSignedIn] runs as soon
 * as VTOP lets the user in; the app then asks for the semester ([ChooseSemester]). [core] is the Rust
 * core (a stand-in in previews). Flows `login.sign_in`, `login.submit_otp`, `login.resend_otp`,
 * `login.cancel_otp`; log src `ui.login`. Fills from and offers to save to the phone's password
 * manager ([SavedPasswords]).
 */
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
    // What the form found missing before asking VTOP.
    var usernameError by remember { mutableStateOf<String?>(null) }
    var passwordError by remember { mutableStateOf<String?>(null) }
    var phase by remember { mutableStateOf<LoginPhase>(LoginPhase.Form) }
    val signingIn = phase == LoginPhase.SigningIn
    val rejected = phase == LoginPhase.Rejected
    val problem = (phase as? LoginPhase.Failed)?.problem
    val passwordMessage = passwordError ?: "VTOP didn't accept this username and password".takeIf { rejected }
    // Typing again clears VTOP's no.
    val edited = { if (rejected) phase = LoginPhase.Form }
    val haptics = rememberHaptics()
    val context = LocalContext.current
    // A saved password from the phone's password manager, offered once when the form opens empty.
    var picked by remember { mutableStateOf<Pair<String, String>?>(null) }
    var offered by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (offered || username.isNotEmpty()) return@LaunchedEffect
        offered = true
        SavedPasswords.pick(context)?.let { (id, pass) ->
            if (username.isNotEmpty() || password.isNotEmpty()) return@let
            username = id
            password = pass
            picked = id to pass
        }
    }

    /** VTOP let the user in: offers to save what they typed (unless it came from the password manager), then goes on. */
    fun signedIn() {
        val typed = username.trim() to password
        if (typed != picked) SavedPasswords.offerSave(context, typed.first, typed.second)
        onSignedIn()
    }

    fun submit() {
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
                    core().signIn(id, username.trim(), password)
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
                        is CoreException.InvalidCredentials -> LoginPhase.Rejected
                        // VTOP's OTP error always carries when it mailed the code.
                        is CoreException.OtpRequired -> e.issuedAt?.let { LoginPhase.Otp(OtpChallenge(e.reason, it.toLong(), "login", "ui.login")) } ?: LoginPhase.Failed(problemOf(e, flowId))
                        else -> LoginPhase.Failed(problemOf(e, flowId))
                    }
                },
            )
            phase = next
            Log.info("ui.login", "sign-in result", flowId, mapOf("otp" to "${next is LoginPhase.Otp}", "rejected" to "${next == LoginPhase.Rejected}", "problem" to "${(next as? LoginPhase.Failed)?.problem?.kind}"))
        }
    }

    // The fields sit on their segments (Account's look): no outline at rest, the primary one while typing.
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
                // The mark with two small companions: a calendar and a tick.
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
                AnimatedVisibility(problem != null) {
                    problem?.let {
                        ProblemBanner(it, { phase = LoginPhase.Form }, Modifier.padding(bottom = Space.lg), onRetry = ::submit, onSignIn = null)
                    }
                }
                // One segmented block of the two fields, as on the Account page.
                Column(Modifier.clip(MaterialTheme.shapes.extraLarge), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                Box(segmentModifier(usernameError != null || rejected), Alignment.CenterStart) {
                OutlinedTextField(
                    vitapmate.ui.rememberSyncedTextFieldState(username) {
                        username = it
                        usernameError = null
                        edited()
                    },
                    Modifier.fillMaxWidth().padding(4.dp).testTag("login.username").semantics { contentType = ContentType.Username },
                    enabled = !signingIn,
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
                    enabled = !signingIn,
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
                    ::submit,
                    modifier = Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("login.submit"),
                    enabled = !signingIn,
                    shapes = ButtonDefaults.shapes(),
                ) {
                    if (signingIn) {
                        LoadingIndicator(Modifier.size(24.dp).testTag("login.loading"))
                        Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                        Text("Signing in…", style = MaterialTheme.typography.titleSmall)
                    } else {
                        Text("Sign in", style = MaterialTheme.typography.titleSmall)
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
                    attempt { flow("login.cancel_otp") { id -> core().cancelOtp(id) } }
                }
            },
            core = core,
        )
    }
}
