package vitapmate.ui

import vitapmate.data.toasts
import vitapmate.data.AppStore
import vitapmate.data.rejected
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import androidx.compose.runtime.*
import androidx.compose.animation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.*
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import kotlinx.coroutines.launch
import vitapmate.core.PageActivity
import vitapmate.data.PageState
import vitapmate.data.ProblemKind
import vitapmate.data.coreFlow
import vitapmate.data.orNull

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
            val activity = s.activity
            LaunchedEffect((activity as? PageActivity.Stale)?.problem) {
                val p = (activity as? PageActivity.Stale)?.problem ?: return@LaunchedEffect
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
                    PausedBanner(s.updatedAt, refresh)
                    Box(Modifier.weight(1f)) { if (isEmpty(s.data)) ScrollCentered(content = empty) else content(s.data) }
                }
            }
        }
        if (pullToRefresh) {
            val pull = rememberPullToRefreshState()
            LaunchedEffect(pull) { snapshotFlow { pull.distanceFraction >= 1f }.drop(1).collect { if (it && !busy) haptics.threshold() } }
            PullToRefreshBox(
                busy,
                refresh,
                boxModifier.testTag("page.ready"),
                pull,
                indicator = { PullToRefreshDefaults.LoadingIndicator(pull, busy, Modifier.align(Alignment.TopCenter)) },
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
private fun PausedBanner(savedAt: Long, refresh: () -> Unit) {
    val pageScope = (LocalRoute.current as? Route.Screen)?.id?.let(::featureRouteToPageScope) ?: return
    val config = AppStore.view.clientConfig
    val paused = config.pausedFor(pageScope) ?: return
    val openUpdate = LocalOpenUpdateUrl.current
    val openNotice = LocalOpenNotice.current
    val updateUrl = config.updateUrlFor(paused)?.takeIf { paused.fixBuild != null || config.update?.updateAvailable == true || paused.updateUrl != null }
    val notice = paused.noticeId?.let(config::noticeById)
    val scope = rememberCoroutineScope()
    PausedScopeBanner(
        paused,
        onUpdate = if (updateUrl != null && openUpdate != null) ({ openUpdate(updateUrl) }) else null,
        onDetails = if (notice != null && openNotice != null) ({ openNotice(notice) }) else null,
        onCheckAgain = {
            scope.launch {
                // Offline or server down: the banner stays as it was.
                orNull { coreFlow("config.refresh") { c, f -> c.refreshClientConfig(f) } }
                if (AppStore.view.clientConfig.pausedFor(pageScope) == null) refresh()
            }
        },
        modifier = Modifier.padding(horizontal = Space.page, vertical = Space.xs),
        savedAt = savedAt,
    )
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
