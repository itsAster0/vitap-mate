package vitapmate

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.MutatePriority
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.pager.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.*
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.ui.NavDisplay
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.ScreenMeta
import vitapmate.core.SettingsPage
import vitapmate.data.AppCore
import vitapmate.data.Foreground
import vitapmate.data.LocalPageVisible
import vitapmate.data.attempt
import vitapmate.features.account.AccountScreen
import vitapmate.features.account.ConnectedAppsScreen
import vitapmate.features.account.ConnectionScreen
import vitapmate.features.account.FeedbackScreen
import vitapmate.features.community.CommunityScreen
import vitapmate.features.account.VitianBackupScreen
import vitapmate.features.developer.ActivityScreen
import vitapmate.features.developer.DeveloperHost
import vitapmate.features.developer.DeveloperScreen
import vitapmate.features.developer.FlowScreen
import vitapmate.features.developer.InspectorScreen
import vitapmate.features.developer.SyncHistoryScreen
import vitapmate.features.settings.BackgroundSyncSetting
import vitapmate.features.settings.SCRIPT_PACKS
import vitapmate.features.settings.ScriptPackScreen
import vitapmate.features.settings.SettingsPageScreen
import vitapmate.features.settings.SettingsScreen
import vitapmate.features.settings.TabsScreen
import vitapmate.features.settings.ThemeStudioScreen
import vitapmate.features.settings.rememberSettingsRows
import vitapmate.features.settings.rememberSwitchEffects
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.ui.ACCOUNT
import vitapmate.ui.ACTIVITY
import vitapmate.ui.ACTIVITY_HISTORY
import vitapmate.ui.COMMUNITY
import vitapmate.ui.CONNECTED_APPS
import vitapmate.ui.CONNECTION
import vitapmate.ui.VITIAN_BACKUP
import vitapmate.ui.DEVELOPER
import vitapmate.ui.DetailOpener
import vitapmate.ui.FEEDBACK
import vitapmate.ui.INBOX
import vitapmate.ui.INSIGHTS_SETTING
import vitapmate.ui.INSPECTOR
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalOpenDetail
import vitapmate.ui.LocalRoute
import vitapmate.ui.LocalTabReselect
import vitapmate.ui.MORE
import vitapmate.ui.Nav
import vitapmate.ui.NavBarSpace
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.SETTINGS
import vitapmate.ui.SYNC_HISTORY
import vitapmate.ui.UPDATES
import vitapmate.ui.AppTheme
import vitapmate.ui.system.AtmosphereHost
import vitapmate.ui.system.BackdropHost

private sealed interface OverlayEntry {
    val key: String

    data object Empty : OverlayEntry {
        override val key = "__empty__"
    }

    data class Single(val route: Route) : OverlayEntry {
        override val key get() = route.key
    }
}

/**
 * The tab pager moves only by the nav bar. The default connection lets a tab's own horizontal
 * pager (Timetable days, Attendance kinds) drag it while it is between tabs, mid-glide or
 * mid-scrub, and nothing settles it afterwards, leaving it halfway between two tabs.
 */
private val NoTabNestedScroll = object : NestedScrollConnection {}

private val TabSlideSpec = spring<Float>(dampingRatio = 0.88f, stiffness = 950f)

private val PushSpatial = spring<IntOffset>(dampingRatio = 0.94f, stiffness = 620f)
private val PushScale = spring<Float>(dampingRatio = 0.94f, stiffness = 620f)
private val PopSpatial = spring<IntOffset>(dampingRatio = 0.95f, stiffness = 720f)
private val PopScale = spring<Float>(dampingRatio = 0.95f, stiffness = 720f)
private val NavBarSpatial = spring<IntOffset>(dampingRatio = 0.92f, stiffness = 700f)

@Composable
fun Shell(nav: Nav) {
    val tabs = rememberNavTabs()
    val barScroll = rememberNavBarScrollState()
    val scope = rememberCoroutineScope()
    val tabStates = rememberSaveableStateHolder()
    val reselect = remember { MutableSharedFlow<Unit>(extraBufferCapacity = 1) }
    val keys by remember(nav) { derivedStateOf { nav.stack.map { it.key } } }
    val logKeys by remember(nav) { derivedStateOf { nav.stack.map { it.logKey } } }
    val host = LocalHostAppActions.current
    LaunchedEffect(host) { host.followPush() }
    LaunchedEffect(keys, tabs) {
        barScroll.show()
        Log.info("ui.shell", "route ${nav.top.logKey}", fields = mapOf("tab" to nav.tab.orEmpty(), "stack" to logKeys.joinToString(">")))
        StateRegistry.report("route", mapOf("route" to nav.top.logKey, "tab" to nav.tab, "stack" to logKeys, "tabs" to tabs))
    }
    val messOrExams = MessOrExams.ID in tabs
    LaunchedEffect(messOrExams, Foreground.resumes) {
        if (!messOrExams) return@LaunchedEffect
        MessOrExams.refresh()
        while (true) {
            delay(60_000)
            MessOrExams.refresh()
        }
    }
    LaunchedEffect(nav.top.key) { pageOpened(nav.top.key) }
    val barTop = remember { mutableIntStateOf(0) }
    LaunchedEffect(barScroll) {
        snapshotFlow { (barTop.intValue - barScroll.offset).roundToInt().coerceAtLeast(0) }.collect { NavBarSpace.px = it }
    }
    DisposableEffect(Unit) { onDispose { NavBarSpace.px = 0 } }
    val open = LocalOpenRequest.current
    LaunchedEffect(open.screen) {
        val id = open.screen ?: return@LaunchedEffect
        open.screen = null
        when {
            id in tabs -> nav.goTab(id)
            id == INBOX || id == FEEDBACK || id == COMMUNITY || id == UPDATES || featureById(id) != null -> if (nav.top.key != id) nav.push(Route.Screen(id))
        }
    }
    host.HostBackHandler(nav.stack.size == 1 && nav.root.key != tabs.first()) { nav.goTab(tabs.first()) }

    val activeTabIndex = tabs.indexOf(nav.tab).coerceAtLeast(0)
    val tabPager = rememberPagerState(initialPage = activeTabIndex) { tabs.size }
    var scrubbing by remember { mutableStateOf(false) }
    val scrubTarget = remember { MutableStateFlow<Float?>(null) }
    var scrubJob by remember { mutableStateOf<Job?>(null) }
    var glideJob by remember { mutableStateOf<Job?>(null) }
    var lastTabs by remember { mutableStateOf(tabs) }
    var lastSyncedTab by remember { mutableIntStateOf(activeTabIndex) }

    LaunchedEffect(activeTabIndex, tabs) {
        val tabsChanged = tabs != lastTabs
        lastTabs = tabs
        if (tabsChanged) {
            lastSyncedTab = activeTabIndex
            glideJob?.cancel()
            scrubJob?.cancelAndJoin()
            tabPager.scrollToPage(activeTabIndex)
        } else if (!scrubbing && activeTabIndex != lastSyncedTab) {
            lastSyncedTab = activeTabIndex
            glideJob?.cancel()
            glideJob = scope.launch { tabPager.animateScrollToPage(activeTabIndex, animationSpec = TabSlideSpec) }
        }
    }

    // Safety net: whatever stops the pager between tabs (an interrupted glide, the tabs leaving
    // mid-glide, a tab's bringIntoView), it glides on to the tab it belongs on once it is at rest.
    LaunchedEffect(tabPager) {
        snapshotFlow { !scrubbing && !tabPager.isScrollInProgress && abs(tabPager.currentPageOffsetFraction) > 1e-3f }
            .collect { offPage ->
                if (!offPage) return@collect
                glideJob?.cancel()
                glideJob = scope.launch { tabPager.animateScrollToPage(lastSyncedTab, animationSpec = TabSlideSpec) }
            }
    }

    val hasTabsRoot by remember(nav, tabs) {
        derivedStateOf { (nav.stack.firstOrNull() as? Route.Screen)?.id in tabs }
    }
    val atTabsRoot by remember(nav, tabs) {
        derivedStateOf { hasTabsRoot && nav.stack.size == 1 }
    }
    val overlayStack: List<OverlayEntry> by remember(nav, tabs) {
        derivedStateOf {
            if (hasTabsRoot) {
                buildList(nav.stack.size) {
                    add(OverlayEntry.Empty)
                    for (i in 1 until nav.stack.size) add(OverlayEntry.Single(nav.stack[i]))
                }
            } else {
                nav.stack.map { OverlayEntry.Single(it) }
            }
        }
    }
    // Keep neighbouring tabs composed after cold start settles, one at a time, so tab switches
    // stay warm without adding work to cold start; tabs stay mounted under pushed screens so
    // popping back to a tab never tears down or re-composes the root tabs.
    var warmBeyond by remember { mutableIntStateOf(0) }
    val maxWarmBeyond = (tabs.size - 1).coerceAtMost(2)
    LaunchedEffect(maxWarmBeyond) {
        withFrameNanos {}
        delay(350)
        for (count in 1..maxWarmBeyond) {
            warmBeyond = count
            if (count < maxWarmBeyond) delay(200)
        }
    }
    val tabsProgress = remember { Animatable(if (atTabsRoot) 0f else 1f) }
    LaunchedEffect(atTabsRoot) {
        tabsProgress.animateTo(if (atTabsRoot) 0f else 1f, if (atTabsRoot) PopScale else PushScale)
    }
    val hideTabs by remember { derivedStateOf { !atTabsRoot && tabsProgress.value >= 0.999f } }

    val scriptScreens = rememberScriptScreens()
    // An unresolved pack must not mount native pages and start their fetches.
    if (scriptScreens == null) {
        vitapmate.ui.ScriptSkeleton()
        return
    }
    val design = AppTheme.design
    CompositionLocalProvider(LocalScriptScreens provides scriptScreens) {
    BackdropHost(
        enabled = design.needsBackdrop,
        modifier = Modifier.fillMaxSize().nestedScroll(barScroll.connection),
        content = {
            if (hasTabsRoot) {
            HorizontalPager(
                state = tabPager,
                modifier = Modifier
                    .fillMaxSize()
                    .graphicsLayer {
                        val p = tabsProgress.value
                        translationX = -size.width * 0.25f * p
                        val s = 1f - 0.05f * p
                        scaleX = s
                        scaleY = s
                        alpha = if (!atTabsRoot && p >= 0.999f) 0f else 1f
                    }
                    .then(if (hideTabs) Modifier.clearAndSetSemantics {} else Modifier)
                    .then(
                        if (!atTabsRoot) {
                            Modifier.pointerInput(Unit) {
                                awaitPointerEventScope {
                                    while (true) {
                                        awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
                                    }
                                }
                            }
                        } else {
                            Modifier
                        },
                    ),
                userScrollEnabled = false,
                pageNestedScrollConnection = NoTabNestedScroll,
                beyondViewportPageCount = warmBeyond,
                key = { idx -> tabs[idx] },
            ) { idx ->
                val tabRoute = Route.Screen(tabs[idx])
                val tabVisible = idx == activeTabIndex && atTabsRoot
                CompositionLocalProvider(
                    LocalIsTabRoot provides true,
                    LocalPageVisible provides tabVisible,
                    LocalTabReselect provides reselect,
                    LocalRoute provides tabRoute,
                ) {
                    Entry(tabRoute, tabStates)
                }
            }
        }
        val depth = (overlayStack.size - 1).toFloat()
        NavDisplay(
            backStack = overlayStack,
            onBack = nav::pop,
            modifier = Modifier.fillMaxSize(),
            transitionSpec = {
                // Pure GPU slide + scale avoids allocating a full-screen saveLayer alpha FBO on push.
                ContentTransform(
                    targetContentEnter = slideInHorizontally(PushSpatial) { it },
                    initialContentExit = slideOutHorizontally(PushSpatial) { -it / 4 } +
                        scaleOut(PushScale, targetScale = 0.95f),
                    targetContentZIndex = depth,
                )
            },
            popTransitionSpec = {
                ContentTransform(
                    targetContentEnter = slideInHorizontally(PopSpatial) { -it / 4 } +
                        scaleIn(PopScale, initialScale = 0.95f),
                    initialContentExit = slideOutHorizontally(PopSpatial) { it },
                    targetContentZIndex = depth,
                )
            },
            predictivePopTransitionSpec = {
                ContentTransform(
                    targetContentEnter = scaleIn(PopScale, initialScale = 0.94f) +
                        fadeIn(tween(200, easing = LinearOutSlowInEasing), initialAlpha = 0.45f),
                    initialContentExit = scaleOut(PopScale, targetScale = 0.88f) +
                        slideOutHorizontally(PopSpatial) { it / 6 } +
                        fadeOut(tween(180, easing = FastOutSlowInEasing)),
                    targetContentZIndex = depth,
                )
            },
            entryProvider = { entry ->
                NavEntry(entry, entry.key) {
                    when (it) {
                        OverlayEntry.Empty -> Unit
                        is OverlayEntry.Single -> Box(Modifier.fillMaxSize()) {
                            // Sibling behind the screen absorbs touches on non-interactive space so
                            // they never reach the retained HorizontalPager below, without sitting on
                            // an ancestor's Final pass (top-down), which cancels child taps and drags.
                            Box(
                                Modifier.fillMaxSize().pointerInput(Unit) {
                                    awaitPointerEventScope {
                                        while (true) {
                                            awaitPointerEvent(PointerEventPass.Initial)
                                        }
                                    }
                                },
                            )
                            CompositionLocalProvider(
                                LocalIsTabRoot provides false,
                                LocalPageVisible provides (it == overlayStack.lastOrNull()),
                                LocalTabReselect provides reselect,
                                LocalRoute provides it.route,
                            ) {
                                Entry(it.route, tabStates)
                            }
                        }
                    }
                }
            },
        )
        },
        overlay = {
            AtmosphereHost(Modifier.fillMaxSize())
            // Starts hidden, so the bar rises into place when the shell first appears (after the splash).
            AnimatedVisibility(
            visibleState = remember { MutableTransitionState(false) }.apply { targetState = nav.stack.size == 1 },
            modifier = Modifier.align(Alignment.BottomCenter),
            enter = slideInVertically(NavBarSpatial) { it } + fadeIn(tween(180, easing = LinearOutSlowInEasing)),
            exit = slideOutVertically(NavBarSpatial) { it } + fadeOut(tween(150, easing = FastOutSlowInEasing)),
        ) {
            DisposableEffect(Unit) {
                onDispose {
                    barTop.intValue = 0
                    barScroll.limit = 0f
                }
            }
            val tabFeatures by remember(tabs) { derivedStateOf { tabs.mapNotNull(::featureById) } }
            NavBar(
                tabs = tabFeatures,
                selectedIndex = activeTabIndex,
                position = { (tabPager.currentPage + tabPager.currentPageOffsetFraction).coerceIn(0f, (tabs.size - 1).coerceAtLeast(0).toFloat()) },
                scroll = barScroll,
                onSelect = { idx ->
                    val id = tabs.getOrNull(idx) ?: return@NavBar
                    if (id == nav.tab) {
                        reselect.tryEmit(Unit)
                    } else {
                        nav.goTab(id)
                    }
                },
                onScrubStart = {
                    glideJob?.cancel()
                    scrubJob?.cancel()
                    scrubbing = true
                    scrubTarget.value = null
                    scrubJob = scope.launch {
                        tabPager.scroll(MutatePriority.UserInput) {
                            scrubTarget.filterNotNull().collect { targetPos ->
                                val current = tabPager.currentPage + tabPager.currentPageOffsetFraction
                                val pagePx = tabPager.layoutInfo.pageSize + tabPager.layoutInfo.pageSpacing
                                if (pagePx > 0) scrollBy((targetPos - current) * pagePx)
                            }
                        }
                    }
                },
                onScrub = { pos -> scrubTarget.value = pos },
                onScrubEnd = { target ->
                    scrubbing = false
                    val scrub = scrubJob
                    scrubJob = null
                    scrubTarget.value = null
                    lastSyncedTab = target
                    tabs.getOrNull(target)?.let { id -> if (id != nav.tab) nav.goTab(id) }
                    glideJob?.cancel()
                    // The scrub holds the pager at UserInput priority until it unwinds; a glide started
                    // before that is refused and the pager stays where the finger left it.
                    glideJob = scope.launch {
                        scrub?.cancelAndJoin()
                        tabPager.animateScrollToPage(target, animationSpec = TabSlideSpec)
                    }
                },
                onEdit = { nav.push(Route.Tabs) },
                modifier = Modifier
                    .navigationBarsPadding()
                    .padding(bottom = 16.dp)
                    .onGloballyPositioned {
                        if (!it.isAttached) return@onGloballyPositioned
                        val h = (it.findRootCoordinates().size.height - it.positionInRoot().y).roundToInt()
                        barTop.intValue = h
                        barScroll.limit = h.toFloat()
                    },
            )
        }
        },
    )
    }
}

@Composable
private fun Entry(route: Route, tabStates: SaveableStateHolder) {
    when (route) {
        Route.Tabs -> TabsScreen()
        Route.ThemeStudio -> ThemeStudioScreen()
        is Route.Settings -> SettingsPageScreen(route.page)
        is Route.FlowLog -> FlowScreen(route.flow)
        is Route.CommunityDraft -> CommunityScreen(draftCode = route.code)
        is Route.Detail -> {
            val detail = featureById(route.feature)?.detail ?: return Page(route.title, "detail") { ComingSoon(route.feature) }
            val nav = LocalNav.current
            val openDetail = remember(route.feature, nav) { DetailOpener(route.feature) { feature, item, title -> nav.push(Route.Detail(feature, item, title)) } }
            Page(route.title, "detail.${route.feature}") { padding ->
                Box(Modifier.padding(top = padding.calculateTopPadding())) {
                    CompositionLocalProvider(
                        LocalContentPadding provides PaddingValues(bottom = padding.calculateBottomPadding()),
                        LocalOpenDetail provides openDetail,
                    ) {
                        detail(route.item)
                    }
                }
            }
        }
        is Route.Screen -> when (route.id) {
            MORE -> MoreScreen()
            SETTINGS -> SettingsScreen()
            INSIGHTS_SETTING -> SettingsPageScreen(SettingsPage.INSIGHTS)
            INSPECTOR -> InspectorScreen()
            ACTIVITY -> ActivityScreen()
            ACTIVITY_HISTORY -> ActivityScreen(showOlder = true)
            SYNC_HISTORY -> {
                val hostActions = LocalHostAppActions.current
                SyncHistoryScreen({ hostActions.nextBackgroundSyncAt() }) { details -> BackgroundSyncSetting(details) }
            }
            DEVELOPER -> {
                val hostActions = LocalHostAppActions.current
                val rows = rememberSettingsRows(SettingsPage.DEVELOPER)
                val onSwitch = rememberSwitchEffects()
                val host = remember(rows, onSwitch, hostActions) {
                    DeveloperHost(
                        rows = rows,
                        onSwitch = onSwitch,
                        onSyncNow = { hostActions.syncNow() },
                        onTestNotification = { hostActions.notifyTest() },
                        onPreviewLiveUpdates = { hostActions.previewLiveUpdates() },
                        onPreviewUpdate = { kind -> hostActions.previewUpdate(kind) },
                        onPreviewConfig = hostActions::previewConfig,
                    )
                }
                DeveloperScreen(host)
            }
            ACCOUNT -> AccountScreen()
            CONNECTED_APPS -> ConnectedAppsScreen()
            CONNECTION -> ConnectionScreen()
            VITIAN_BACKUP -> VitianBackupScreen()
            FEEDBACK -> {
                val hostActions = LocalHostAppActions.current
                FeedbackScreen(
                    appVersion = hostActions.appVersionName,
                    buildCode = hostActions.appVersionCode.takeIf { it in 1L until Long.MAX_VALUE } ?: 0L,
                    platformName = hostActions.platformName,
                    osVersion = hostActions.osVersion,
                )
            }
            UPDATES -> UpdatesScreen()
            INBOX -> InboxScreen()
            COMMUNITY -> CommunityScreen(asTab = LocalIsTabRoot.current)
            SCRIPT_PACKS -> ScriptPackScreen()
            else -> {
                if (route.id.startsWith(SCRIPT_ROUTE)) return ScriptRoute(route.id.removePrefix(SCRIPT_ROUTE))
                val f = featureById(route.id) ?: return Page(route.id, route.id) { ComingSoon(route.id) }
                val scripted = LocalScriptScreens.current[f.id]
                val fullScreen = scripted?.fullScreen ?: f.fullScreen
                if (fullScreen) {
                    return Box(Modifier.fillMaxSize().testTag("screen.${f.id}")) {
                        if (scripted != null) ScriptScreen(f.id) else f.content()
                    }
                }
                val nav = LocalNav.current
                val openDetail = remember(f.id, nav) { DetailOpener(f.id) { feature, item, title -> nav.push(Route.Detail(feature, item, title)) } }
                val toolbar = remember(f.id) { vitapmate.ui.ScriptToolbar() }
                Page(f.label, f.id, { f.actions(this); toolbar.Content() }) { padding ->
                    Box(Modifier.padding(top = padding.calculateTopPadding()).padding(horizontal = 8.dp)) {
                        CompositionLocalProvider(
                            LocalContentPadding provides PaddingValues(bottom = padding.calculateBottomPadding()),
                            vitapmate.ui.LocalScriptToolbar provides toolbar,
                            LocalOpenDetail provides openDetail,
                        ) {
                            tabStates.SaveableStateProvider("tab.${f.id}") {
                                if (scripted != null) ScriptScreen(f.id) else f.content()
                            }
                        }
                    }
                }
            }
        }
    }
}

/** A screen of the script pack that no feature of the app stands for: `script:<id>`, as More lists them. */
internal const val SCRIPT_ROUTE = "script:"

/** Non-detail screens exported by the active script pack, keyed by screen id; empty in Safe Mode. */
internal val LocalScriptScreens = compositionLocalOf<Map<String, ScreenMeta>> { emptyMap() }

@Composable
private fun rememberScriptScreens(): Map<String, ScreenMeta>? {
    var failed by remember { mutableStateOf(false) }
    val status = rememberScriptPackStatus { failed = true }
    val key = status?.let { "${it.version}:${it.sha256Short}:${it.safeMode}" }
    if (failed && status == null) return emptyMap()
    return produceState<Map<String, ScreenMeta>?>(null, key) {
        val current = status ?: return@produceState
        if (current.safeMode) {
            value = emptyMap()
            Log.info("ui.shell", "script screens disabled (safe mode)")
            StateRegistry.report("scriptScreens", mapOf("safeMode" to true, "ids" to emptyList<String>()))
            return@produceState
        }
        val list = attempt { withContext(Dispatchers.IO) { AppCore.await().listScriptScreens() } }
            .onFailure { Log.warn("ui.shell", "listScriptScreens failed: ${it::class.simpleName}: ${it.message}") }
            .getOrNull()
            .orEmpty()
        val mapped = list.filterNot { it.detail }.associateBy { it.id }
        Log.info("ui.shell", "script screens loaded", fields = mapOf("count" to mapped.size.toString(), "ids" to mapped.keys.sorted().joinToString(",")))
        StateRegistry.report("scriptScreens", mapOf("safeMode" to false, "ids" to mapped.keys.sorted()))
        value = mapped
    }.value
}

/** The script pack's screen [id], under its own title, or on its own when it draws its whole screen. */
@Composable
private fun ScriptRoute(id: String) {
    val meta = LocalScriptScreens.current[id]
    if (meta?.fullScreen == true) return Box(Modifier.fillMaxSize().testTag("screen.$SCRIPT_ROUTE$id")) { ScriptScreen(id) }
    Page(meta?.title.orEmpty(), "$SCRIPT_ROUTE$id") { padding ->
        Box(Modifier.padding(top = padding.calculateTopPadding()).padding(horizontal = 8.dp)) {
            CompositionLocalProvider(LocalContentPadding provides PaddingValues(bottom = padding.calculateBottomPadding())) { ScriptScreen(id) }
        }
    }
}
