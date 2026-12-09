package vitapmate.features.vtop

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.LogIn
import com.composables.icons.lucide.Lucide
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import vitapmate.core.SettingChange
import vitapmate.core.SwitchKey
import vitapmate.core.VtopRecentPage
import vitapmate.data.AppCore
import vitapmate.data.Settings
import vitapmate.data.askedOtp
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.data.problemOf
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.platform.nanoTime
import vitapmate.ui.AppDialog
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.ProblemView
import vitapmate.ui.Space
import vitapmate.ui.rememberHaptics
import vitapmate.ui.showToast

private const val SRC = VTOP_LOG_SRC

private class PrepareSlot(var job: Job? = null)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun VtopScreen() {
    val scope = rememberCoroutineScope()
    val background = MaterialTheme.colorScheme.background
    var webState by remember { mutableStateOf(VtopWebState()) }
    val prepare = remember { PrepareSlot() }
    var dark by remember { mutableStateOf(background.luminance() < 0.5f) }
    val compact = Settings.current.vtopCompact
    val desktop = Settings.current.vtopDesktop

    var recent by remember { mutableStateOf(emptyList<VtopPage>()) }
    var searching by remember { mutableStateOf(false) }
    var sidebar by remember { mutableStateOf<List<VtopPage>?>(null) }
    var saved by remember { mutableStateOf<String?>(null) }
    val assets = rememberVtopAssetCache()
    val pull = rememberPullToRefreshState()
    val pullPx = with(LocalDensity.current) { PullToRefreshDefaults.PositionalThreshold.toPx() }
    val haptics = rememberHaptics()
    LaunchedEffect(pull) { snapshotFlow { pull.distanceFraction >= 1f }.drop(1).collect { if (it) haptics.threshold() } }

    lateinit var controller: VtopBrowserController

    fun dispatch(event: VtopWebEvent) {
        val transition = webState.reduce(event, nanoTime() / 1_000_000L)
        webState = transition.state
        for (effect in transition.effects) {
            when (effect) {
                VtopWebEffect.DestroyView -> controller.destroy()
                VtopWebEffect.CancelPrepare -> {
                    prepare.job?.cancel()
                    prepare.job = null
                }
                is VtopWebEffect.Prepare -> {
                    prepare.job?.cancel()
                    prepare.job = scope.launch {
                        var id = ""
                        attempt {
                            flow(effect.flowName) { flowId ->
                                id = flowId
                                controller.flow = flowId
                                // The web view shares the app's cookie store: a confirmed session is all it needs.
                                val fresh = withContext(Dispatchers.IO) { AppCore.await().webSession(flowId, effect.force) }
                                Log.info(SRC, "session ready", flowId, mapOf("force" to effect.force.toString()))
                                dispatch(VtopWebEvent.PrepareSucceeded(effect.requestId, fresh))
                            }
                        }.onFailure { e ->
                            askedOtp(e)
                            val problem = problemOf(e, id)
                            Log.warn(SRC, "not opened: ${e::class.simpleName}", id)
                            dispatch(VtopWebEvent.PrepareFailed(effect.requestId, problem))
                        }
                    }
                }
                is VtopWebEffect.OpenSession -> controller.open(effect.session)
            }
        }
    }

    fun reload(trigger: String) {
        scope.launch { flow("vtop.reload") { id -> Log.info(SRC, "reload", id, mapOf("trigger" to trigger)); controller.reload() } }
    }

    controller = rememberVtopBrowserController(
        onLoginPage = { dispatch(VtopWebEvent.LoginPageHit) },
        onAuthenticated = { dispatch(VtopWebEvent.Authenticated) },
        onLost = { lostFlow -> dispatch(VtopWebEvent.RenderProcessLost(lostFlow)) },
    )
    controller.onVisit = { page ->
        scope.launch {
            orNull { coreFlow("vtop.visit") { c, f -> c.vtopVisited(f, VtopRecentPage(page.url, page.title, page.section)) } }?.let { recent = it.map(::vtopPage) }
        }
    }
    controller.onPull = { d -> scope.launch { pull.snapTo((d / pullPx).coerceAtMost(1.5f)) } }
    controller.onPullEnd = { d ->
        if (d >= pullPx) reload("pull") else scope.launch { pull.animateToHidden() }
    }
    var wasReloading by remember { mutableStateOf(false) }
    LaunchedEffect(controller.reloading) {
        if (controller.reloading) {
            wasReloading = true
        } else {
            if (wasReloading && controller.error == null && webState.phase is VtopWebPhase.Active) haptics.confirm()
            wasReloading = false
            pull.animateToHidden()
        }
    }
    controller.dark = dark
    controller.compact = compact
    controller.desktop = desktop

    LaunchedEffect(Unit) {
        recent = orNull { recentPages() }.orEmpty()
    }
    LaunchedEffect(Unit) { dispatch(VtopWebEvent.Open) }
    DisposableEffect(Unit) {
        onDispose {
            prepare.job?.cancel()
            controller.destroy()
        }
    }

    val phase = webState.phase
    val ready = phase is VtopWebPhase.Active
    // Back steps through VTOP's pages (closing an overlay first) while there is one to go back to;
    // otherwise it is the app's back (predictive) and the screen closes. The arrow always closes.
    val close = rememberVtopBackHandler(enabled = ready && controller.canStepBack) { onUnhandled ->
        controller.back { handled -> if (!handled) onUnhandled() }
    }

    Scaffold(
        topBar = {
            VtopToolbar(
                title = controller.page?.title ?: "VTOP",
                enabled = ready,
                onClose = close,
                onHome = { controller.home() },
                saved = saved,
                onMenu = { scope.launch { saved = withContext(Dispatchers.IO) { formatBytes(assets.bytes()) } } },
                onClearSaved = {
                    scope.launch {
                        flow("vtop.clear_saved") { id ->
                            withContext(Dispatchers.IO) { assets.clear() }
                            Log.info(SRC, "saved files cleared", id)
                        }
                        showToast("Reloading VTOP", "VTOP's site files will reload fresh.")
                        reload("clear_saved")
                    }
                },
                onSearch = {
                    sidebar = null
                    searching = true
                    scope.launch {
                        flow("vtop.search") { id ->
                            val pages = suspendCancellableCoroutine { done -> controller.pages { done.resume(it) } }
                            sidebar = pages
                            Log.info(SRC, "search pages", id, mapOf("pages" to pages.size.toString(), "recent" to recent.size.toString()))
                        }
                    }
                },
                toggles = listOf(
                    VtopToggle("dark", "Dark pages", dark) { dark = !dark; controller.dark = dark; controller.applyPreferences() },
                    VtopToggle("compact", "Compact view", compact) {
                        Settings.set(SettingChange.Switch(SwitchKey.VTOP_COMPACT, !compact))
                        controller.compact = !compact
                        controller.applyPreferences()
                    },
                    VtopToggle("desktop", "Desktop mode", desktop) {
                        Settings.set(SettingChange.Switch(SwitchKey.VTOP_DESKTOP, !desktop))
                        controller.desktop = !desktop
                        controller.applyPreferences()
                    },
                ),
            )
        },
        containerColor = background,
    ) { padding ->
        Box(Modifier.fillMaxSize().padding(padding)) {
            // The view starts while the session is prepared, so its start-up overlaps the network work.
            VtopWebSurface(
                state = webState,
                controller = controller,
                background = background,
                onViewAttached = { generation -> dispatch(VtopWebEvent.ViewAttached(generation)) },
                modifier = Modifier.fillMaxSize().testTag("vtop.web"),
            )
            if (ready) PullToRefreshDefaults.LoadingIndicator(pull, controller.reloading, Modifier.align(Alignment.TopCenter).testTag("vtop.pull"))
            if (ready && controller.busy) {
                val bar = Modifier.fillMaxWidth().align(Alignment.TopCenter).testTag("vtop.progress")
                if (controller.pageLoading && controller.progress in 1..99) LinearWavyProgressIndicator({ controller.progress / 100f }, bar)
                else LinearWavyProgressIndicator(bar)
            }
            if (ready && !controller.hasContent) {
                Box(Modifier.fillMaxSize().background(background), Alignment.Center) { LoadingIndicator() }
            }
            val notice = controller.error
            if (ready && notice != null) {
                Column(
                    Modifier.fillMaxWidth().padding(Space.md).clip(MaterialTheme.shapes.large)
                        .background(MaterialTheme.colorScheme.surfaceContainerHigh)
                        .border(1.dp, MaterialTheme.colorScheme.outlineVariant, MaterialTheme.shapes.large)
                        .padding(Space.lg).testTag("vtop.notice"),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(notice, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
                    Button({ controller.home(reload = true) }, Modifier.padding(top = Space.md).testTag("vtop.notice.home"), variant = ButtonVariant.Outline) { Text("Open Home") }
                }
            }
            when (phase) {
                is VtopWebPhase.Failed -> Box(Modifier.fillMaxSize().background(background), Alignment.Center) {
                    ProblemView(phase.problem, onRetry = { dispatch(VtopWebEvent.Retry) })
                }
                is VtopWebPhase.Crashed -> Box(Modifier.fillMaxSize().background(background), Alignment.Center) {
                    ProblemView(phase.problem, onRetry = { dispatch(VtopWebEvent.Retry) })
                }
                is VtopWebPhase.Preparing -> VtopLoading(phase.force)
                is VtopWebPhase.WaitingForView -> VtopLoading(phase.recovery == VtopRecovery.AutoRelogin)
                is VtopWebPhase.Active -> {}
            }
        }
    }

    if (searching) {
        VtopSearch(sidebar, recent, onSelect = { page ->
            searching = false
            scope.launch {
                flow("vtop.open_page") { id ->
                    Log.info(SRC, "open page", id, mapOf("menu" to vtopUrlPath(page.url), "recent" to (page in recent).toString()))
                    controller.openMenu(page.url)
                }
            }
        }, onDismiss = { searching = false })
    }

    if (phase is VtopWebPhase.Active && phase.recovery == VtopRecovery.PromptRelogin) {
        AppDialog(
            { dispatch(VtopWebEvent.DismissReloginPrompt) },
            "Signed out of VTOP",
            "Sign in",
            { dispatch(VtopWebEvent.ConfirmRelogin) },
            Modifier.testTag("vtop.relogin.dialog"),
            icon = Lucide.LogIn,
            confirmTag = "vtop.relogin.confirm",
        ) { Text("VTOP signed you out. Sign in again?") }
    }
}

private suspend fun recentPages(): List<VtopPage> =
    coreFlow("vtop.recent") { c, f -> c.vtopRecent(f) }.map(::vtopPage)

private fun vtopPage(page: VtopRecentPage) = VtopPage(page.url, page.title, page.section)
