package vitapmate.ui

import vitapmate.data.toasts
import vitapmate.data.AppStore
import vitapmate.data.OtpPrompt
import vitapmate.data.demo
import vitapmate.data.rejected
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import androidx.compose.runtime.*
import androidx.compose.animation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.*
import androidx.compose.material3.*
import androidx.compose.material3.IconButton as M3IconButton
import androidx.compose.material3.pulltorefresh.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.ShieldCheck
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.X
import kotlinx.coroutines.launch
import vitapmate.core.GmailAutofill
import vitapmate.core.PageActivity
import vitapmate.core.PausedScope
import vitapmate.core.StatusFixAction
import vitapmate.data.PageState
import vitapmate.data.ProblemKind
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.SurfaceRole

/**
 * Every screen's states in one place. [PageState.Loading]: [loading] (a skeleton). [PageState.Ready]:
 * pull to refresh and [content] ([empty] when [isEmpty]); a failed refresh shows as a toast with
 * Retry (the data stays), and the data's age is in [LocalUpdated] for an [UpdatedFooter].
 * [PageState.Failed] (nothing cached): a full-screen [ProblemView]. A fetch queued behind other
 * pages says so in a line on top (`waiting`). [onRefresh] runs for pulls and
 * retries and handles its own errors (they arrive as a new state).
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun <T> PageScaffold(
    state: PageState<T>,
    onRefresh: suspend () -> Unit,
    isEmpty: (T) -> Boolean,
    empty: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    pullToRefresh: Boolean = true,
    loading: @Composable () -> Unit = { SkeletonList(Modifier.padding(Space.page)) },
    content: @Composable (T) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val latest by rememberUpdatedState(state)
    val routeId = (LocalRoute.current as? Route.Screen)?.id
    val config = AppStore.view.clientConfig
    val paused = remember(config, routeId) { routeId?.let(config::pausedForRoute) }
    val pageScope = paused?.scope
    val refresh: () -> Unit = {
        if (!busy) scope.launch {
            busy = true
            try { onRefresh() } finally { busy = false }
            // Pulls and retries only: the student asked, so the result is felt (an OTP prompt is not a failure).
            when (val now = latest) {
                is PageState.Ready -> when (val a = now.activity) {
                    is PageActivity.Stale -> if (a.problem.toasts) haptics.reject()
                    PageActivity.Idle, is PageActivity.Refreshing -> haptics.confirm()
                }
                is PageState.Failed -> if (now.problem.toasts) haptics.reject()
                is PageState.Loading -> {}
            }
        }
    }
    val check = rememberConfigCheck(pageScope, onCleared = refresh)
    // While paused a fetch is doomed (a duplicate toast and a reject buzz): a pull checks the pause instead.
    val pull: () -> Unit = if (paused != null) check.check else refresh
    val effects = MaterialTheme.motionScheme.defaultEffectsSpec<Float>()
    val fastEffects = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
    // A cached page answers within a few frames: show it outright rather than flash a skeleton.
    var settled by remember { mutableStateOf(state !is PageState.Loading) }
    if (!settled) {
        LaunchedEffect(Unit) { delay(Motion.SLOW.toLong()); settled = true }
    }
    val readyContent: @Composable (PageState.Ready<T>, Modifier) -> Unit = { s, boxModifier ->
        val ready: @Composable () -> Unit = {
            // Each new failure once, as a toast: "Sign in" when the account needs it, else Retry.
            // Only for refreshes the student asked for (unless "Show background errors"); an
            // OTP is part of signing in, not an error: its prompt handles it (Problem.toasts).
            val signIn = LocalSignIn.current
            val openAutofill = LocalOpenOtpAutofill.current
            val otpOpen by OtpPrompt.challenge.collectAsState()
            val activity = s.activity
            val needsOtp = paused == null && otpOpen == null && (activity as? PageActivity.Stale)?.problem?.kind == ProblemKind.OTP_NEEDED
            var otpDismissed by remember(s.updatedAt, activity) { mutableStateOf(false) }
            LaunchedEffect((activity as? PageActivity.Stale)?.problem) {
                val p = (activity as? PageActivity.Stale)?.problem ?: return@LaunchedEffect
                // The paused banner already says so on this page.
                if (p.kind == ProblemKind.FEATURE_PAUSED && paused != null) return@LaunchedEffect
                val action = when {
                    p.kind == ProblemKind.SIGN_IN_NEEDED && signIn != null -> (if (AppStore.view.account.rejected) "Update password" else "Sign in") to signIn
                    p.retryable -> "Try again" to refresh
                    else -> null
                }
                showToast(p, action)
            }
            CompositionLocalProvider(LocalUpdated provides (s.updatedAt to (activity is PageActivity.Refreshing))) {
                Column(Modifier.fillMaxSize()) {
                    Waiting((activity as? PageActivity.Refreshing)?.waiting)
                    paused?.let { PausedBanner(it, s.updatedAt, check) }
                    AnimatedVisibility(needsOtp && !otpDismissed, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
                        OtpNeededBanner(
                            savedAt = s.updatedAt,
                            busy = busy,
                            onVerify = refresh,
                            onAutofill = openAutofill?.takeIf { !AppStore.view.account.demo },
                            onDismiss = { otpDismissed = true },
                        )
                    }
                    Box(Modifier.weight(1f)) { if (isEmpty(s.data)) ScrollCentered(content = empty) else content(s.data) }
                }
            }
        }
        if (pullToRefresh) {
            val pullState = rememberPullToRefreshState()
            LaunchedEffect(pullState) { snapshotFlow { pullState.distanceFraction >= 1f }.drop(1).collect { if (it && !busy) haptics.threshold() } }
            val pulling = busy || check.state == ConfigCheckState.Checking
            PullToRefreshBox(
                pulling,
                pull,
                boxModifier.testTag("page.ready"),
                pullState,
                indicator = { PullToRefreshDefaults.LoadingIndicator(pullState, pulling, Modifier.align(Alignment.TopCenter)) },
            ) { ready() }
        } else {
            // In a sheet a pull would drag the sheet: the screen offers its own refresh.
            Box(boxModifier.testTag("page.ready")) { ready() }
        }
    }
    val initialKind = remember { state::class }
    var kindChanged by remember { mutableStateOf(false) }
    if (state::class != initialKind) kindChanged = true
    if (!kindChanged && state is PageState.Ready) {
        readyContent(state, modifier.fillMaxSize())
        return
    }
    AnimatedContent(
        state,
        modifier.fillMaxSize(),
        transitionSpec = {
            if (!settled && initialState is PageState.Loading) EnterTransition.None togetherWith ExitTransition.None
            else fadeIn(effects) togetherWith fadeOut(fastEffects)
        },
        contentKey = { it::class },
    ) { s ->
        when (s) {
            is PageState.Loading -> Column(Modifier.fillMaxSize().testTag("page.loading")) {
                Waiting(s.waiting)
                AnimatedVisibility(settled, enter = fadeIn(effects), exit = ExitTransition.None) { loading() }
            }
            is PageState.Failed -> ScrollCentered(Modifier.testTag("page.failed")) { ProblemView(s.problem, refresh, busy = busy) }
            is PageState.Ready -> readyContent(s, Modifier.fillMaxSize())
        }
    }
}

/** The server paused this screen's page on this version: say so above the saved data, which stays. */
@Composable
private fun PausedBanner(paused: PausedScope, savedAt: Long, check: ConfigCheckHandle) {
    val config = AppStore.view.clientConfig
    val openUpdate = LocalOpenUpdateUrl.current
    val openNotice = LocalOpenNotice.current
    val fix = paused.fixAction
    val notice = paused.noticeId?.let(config::noticeById)
    PausedScopeBanner(
        paused,
        onUpdate = if (fix is StatusFixAction.Update && openUpdate != null) ({ openUpdate(fix.url) }) else null,
        // The status sheet (LocalOpenPaused) explains it best; the note is the fallback.
        onDetails = if (LocalOpenPaused.current == null && notice != null && openNotice != null) ({ openNotice(notice) }) else null,
        onCheckAgain = check.check,
        // Inside the shell's 8 dp inset: 8 + 8 lines it up with the cards below at 16 dp.
        modifier = Modifier.padding(horizontal = Space.sm, vertical = Space.xs),
        savedAt = savedAt,
        checkedJustNow = check.state == ConfigCheckState.StillPaused,
    )
}

/** Passive refresh deferred login when no OTP auto-fill is set up: show saved data with opt-in verify. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun OtpNeededBanner(
    savedAt: Long,
    busy: Boolean,
    onVerify: () -> Unit,
    onAutofill: (() -> Unit)?,
    onDismiss: () -> Unit,
) {
    val tones = AppTheme.tones
    val tone = tones.accentTone
    val design = AppTheme.design
    val scheme = MaterialTheme.colorScheme
    val title = if (savedAt > 0) "Showing saved data · ${ago(savedAt)}" else "Showing saved data"
    val reconnect = OtpAutofill.state.gmail == GmailAutofill.NEEDS_RECONNECT
    design.surface.Container(
        role = SurfaceRole.Card,
        modifier = Modifier.fillMaxWidth().padding(horizontal = Space.sm, vertical = Space.xs).testTag("otp.banner"),
        shape = design.surface.containerShape(SurfaceRole.Card, design.shapes.extraLargeIncreased),
        fill = tone.subtle,
        borderColor = null,
        onClick = null,
        padding = PaddingValues(start = Space.md, end = Space.xs, top = Space.md, bottom = Space.md),
    ) {
        Column {
            Row(verticalAlignment = Alignment.Top) {
                design.surface.Badge(BadgeRole.Status, tone.base, Modifier.size(40.dp), variant = 0) {
                    Icon(Lucide.ShieldCheck, null, Modifier.size(20.dp), tint = tone.subtle)
                }
                Spacer(Modifier.width(Space.md))
                Column(Modifier.weight(1f).padding(top = 2.dp)) {
                    Text(title, style = MaterialTheme.typography.titleSmallEmphasized, color = tone.onSubtle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("Verify with an email code to load updates.", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                M3IconButton(onDismiss, Modifier.size(36.dp).testTag("otp.banner.dismiss")) {
                    Icon(Lucide.X, "Dismiss", Modifier.size(16.dp), tint = tone.onSubtle)
                }
            }
            FlowRow(
                Modifier.padding(top = Space.md, end = Space.sm),
                horizontalArrangement = Arrangement.spacedBy(Space.sm),
                verticalArrangement = Arrangement.spacedBy(Space.xs),
            ) {
                Button(
                    onVerify.takeIf { !busy },
                    Modifier.testTag("otp.banner.verify"),
                    size = ButtonSize.Sm,
                    prefix = Lucide.RefreshCw,
                ) { Text("Verify & refresh", maxLines = 1, overflow = TextOverflow.Ellipsis) }
                onAutofill?.let {
                    Button(
                        it,
                        Modifier.testTag("otp.banner.autofill"),
                        variant = ButtonVariant.Tonal,
                        size = ButtonSize.Sm,
                        prefix = Lucide.Sparkles,
                    ) { Text(if (reconnect) "Reconnect Gmail" else "Auto-fill OTPs", maxLines = 1, overflow = TextOverflow.Ellipsis) }
                }
            }
        }
    }
}

@Composable
private fun Waiting(text: String?) {
    // The last text stays while the line folds away.
    var last by remember { mutableStateOf(text) }
    if (text != null) last = text
    AnimatedVisibility(text != null, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
        Box(Modifier.fillMaxWidth().padding(vertical = Space.sm), Alignment.Center) { UpdatedLine(0, refreshing = true, busy = last.orEmpty()) }
    }
}

@Composable
private fun ScrollCentered(modifier: Modifier = Modifier, content: @Composable () -> Unit) = BoxWithConstraints(modifier.fillMaxSize()) {
    Box(Modifier.verticalScroll(rememberScrollState()).fillMaxWidth().heightIn(min = maxHeight), Alignment.Center) { content() }
}
