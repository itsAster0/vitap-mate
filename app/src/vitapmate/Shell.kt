package vitapmate

import androidx.activity.compose.BackHandler
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.MutatePriority
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.pager.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.*
import androidx.compose.ui.*
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.*
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.ui.NavDisplay
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import vitapmate.core.SettingsPage
import vitapmate.data.Foreground
import vitapmate.features.account.AccountScreen
import vitapmate.features.account.ConnectedAppsScreen
import vitapmate.features.account.ConnectionScreen
import vitapmate.features.developer.ActivityScreen
import vitapmate.features.developer.DeveloperHost
import vitapmate.features.developer.DeveloperScreen
import vitapmate.features.developer.FlowScreen
import vitapmate.features.developer.InspectorScreen
import vitapmate.features.developer.SyncHistoryScreen
import vitapmate.features.developer.UpdatePreviewKind
import vitapmate.features.settings.BackgroundSyncSetting
import vitapmate.features.settings.SettingsPageScreen
import vitapmate.features.settings.SettingsScreen
import vitapmate.features.settings.TabsScreen
import vitapmate.features.settings.rememberSettingsRows
import vitapmate.features.settings.rememberSwitchEffects
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.ui.ACCOUNT
import vitapmate.ui.ACTIVITY
import vitapmate.ui.ACTIVITY_HISTORY
import vitapmate.ui.CONNECTED_APPS
import vitapmate.ui.CONNECTION
import vitapmate.ui.DEVELOPER
import vitapmate.ui.DetailOpener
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

/** Entry in [NavDisplay]: all bar tabs share [Tabs] (gliding in [HorizontalPager]); pushed screens are [Single]. */
private sealed interface DisplayEntry {
    val key: String

    data object Tabs : DisplayEntry {
        override val key = "__tabs__"
    }

    data class Single(val route: Route) : DisplayEntry {
        override val key get() = route.key
    }
}

/**
 * The tab pager moves only by the nav bar. The default connection lets a tab's own horizontal
 * pager (Timetable days, Attendance kinds) drag it while it is between tabs, mid-glide or
 * mid-scrub, and nothing settles it afterwards, leaving it halfway between two tabs.
 */
private val NoTabNestedScroll = object : NestedScrollConnection {}

/** Snappy, fluid spring for gliding between tabs and settling after a nav-bar scrub. */
private val TabSlideSpec = spring<Float>(dampingRatio = 0.88f, stiffness = 950f)

/** Fluid full-screen push/pop springs: fast initial launch with velvety deceleration, zero bounce. */
private val PushSpatial = spring<IntOffset>(dampingRatio = 0.94f, stiffness = 620f)
private val PushScale = spring<Float>(dampingRatio = 0.94f, stiffness = 620f)
private val PopSpatial = spring<IntOffset>(dampingRatio = 0.95f, stiffness = 720f)
private val PopScale = spring<Float>(dampingRatio = 0.95f, stiffness = 720f)
private val NavBarSpatial = spring<IntOffset>(dampingRatio = 0.92f, stiffness = 700f)

/** Signed in: the screen on top of the back stack, the floating nav bar over it on tab roots. */
@Composable
fun Shell(nav: Nav) {
    val tabs = rememberNavTabs()
    val barScroll = rememberNavBarScrollState()
    val scope = rememberCoroutineScope()
    // Keeps each tab's saveable state (scroll, selections) while another tab is shown.
    val tabStates = rememberSaveableStateHolder()
    val reselect = remember { MutableSharedFlow<Unit>(extraBufferCapacity = 1) }
    val keys by remember(nav) { derivedStateOf { nav.stack.map { it.key } } }
    // Connected apps' session requests, answered on screen as the server lists them.
    val context = LocalContext.current.applicationContext
    LaunchedEffect(Unit) { Push.follow(context) }
    LaunchedEffect(keys, tabs) {
        barScroll.show()
        Log.info("ui.shell", "route ${nav.top.key}", fields = mapOf("tab" to nav.tab.orEmpty(), "stack" to keys.joinToString(">")))
        StateRegistry.report("route", mapOf("route" to nav.top.key, "tab" to nav.tab, "stack" to keys, "tabs" to tabs))
    }
    // The Mess or exams tab picks its page from the exam schedule (read again each time the app comes back) and the clock.
    val messOrExams = MessOrExams.ID in tabs
    LaunchedEffect(messOrExams, Foreground.resumes) {
        if (!messOrExams) return@LaunchedEffect
        MessOrExams.refresh()
        while (true) {
            delay(60_000)
            MessOrExams.refresh()
        }
    }
    // Opening a page sees its changes in the inbox.
    LaunchedEffect(nav.top.key) { pageOpened(nav.top.key) }
    // The bar's top above the window's bottom, before the scroll offset; NavBarSpace adds it.
    val barTop = remember { mutableIntStateOf(0) }
    LaunchedEffect(barScroll) {
        snapshotFlow { (barTop.intValue - barScroll.offset).roundToInt().coerceAtLeast(0) }.collect { NavBarSpace.px = it }
    }
    DisposableEffect(Unit) { onDispose { NavBarSpace.px = 0 } }
    // A change notification or a launcher shortcut was tapped: its tab, else its screen.
    val open = LocalOpenRequest.current
    LaunchedEffect(open.screen) {
        val id = open.screen ?: return@LaunchedEffect
        open.screen = null
        when {
            id in tabs -> nav.goTab(id)
            id == INBOX || featureById(id) != null -> if (nav.top.key != id) nav.push(Route.Screen(id))
        }
    }
    // Back on a tab other than the first goes to the first, then leaves the app.
    BackHandler(nav.stack.size == 1 && nav.root.key != tabs.first()) { nav.goTab(tabs.first()) }

    val activeTabIndex = tabs.indexOf(nav.tab).coerceAtLeast(0)
    val tabPager = rememberPagerState(initialPage = activeTabIndex) { tabs.size }
    var scrubbing by remember { mutableStateOf(false) }
    val scrubTarget = remember { MutableStateFlow<Float?>(null) }
    var scrubJob by remember { mutableStateOf<Job?>(null) }
    var glideJob by remember { mutableStateOf<Job?>(null) }
    var lastTabs by remember { mutableStateOf(tabs) }
    var lastSyncedTab by remember { mutableIntStateOf(activeTabIndex) }

    // Keep the pager synced with external tab switches (BackHandler, shortcuts, More tiles, tab edits).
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

    val displayStack: List<DisplayEntry> by remember(nav, tabs) {
        derivedStateOf {
            nav.stack.mapIndexed { i, r ->
                if (i == 0 && (r as? Route.Screen)?.id in tabs) DisplayEntry.Tabs else DisplayEntry.Single(r)
            }
        }
    }

    Box(Modifier.fillMaxSize().nestedScroll(barScroll.connection)) {
        // Depth-ordered z-index keeps the top-most screen above the receding page on both push and pop.
        val depth = (displayStack.size - 1).toFloat()
        NavDisplay(
            backStack = displayStack,
            onBack = nav::pop,
            transitionSpec = {
                ContentTransform(
                    targetContentEnter = slideInHorizontally(PushSpatial) { it },
                    initialContentExit = slideOutHorizontally(PushSpatial) { -it / 4 } +
                        scaleOut(PushScale, targetScale = 0.95f) +
                        fadeOut(tween(220, easing = FastOutSlowInEasing), targetAlpha = 0.45f),
                    targetContentZIndex = depth,
                )
            },
            popTransitionSpec = {
                ContentTransform(
                    targetContentEnter = slideInHorizontally(PopSpatial) { -it / 4 } +
                        scaleIn(PopScale, initialScale = 0.95f) +
                        fadeIn(tween(200, easing = LinearOutSlowInEasing), initialAlpha = 0.45f),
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
                        DisplayEntry.Tabs -> HorizontalPager(
                            state = tabPager,
                            modifier = Modifier.fillMaxSize(),
                            userScrollEnabled = false,
                            pageNestedScrollConnection = NoTabNestedScroll,
                            beyondViewportPageCount = 0,
                            key = { idx -> tabs[idx] },
                        ) { idx ->
                            val tabRoute = Route.Screen(tabs[idx])
                            CompositionLocalProvider(
                                LocalIsTabRoot provides true,
                                LocalTabReselect provides reselect,
                                LocalRoute provides tabRoute,
                            ) {
                                Entry(tabRoute, tabStates)
                            }
                        }
                        is DisplayEntry.Single -> CompositionLocalProvider(
                            LocalIsTabRoot provides false,
                            LocalTabReselect provides reselect,
                            LocalRoute provides it.route,
                        ) {
                            Entry(it.route, tabStates)
                        }
                    }
                }
            },
        )
        AnimatedVisibility(
            nav.stack.size == 1,
            Modifier.align(Alignment.BottomCenter),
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
                        val h = (it.findRootCoordinates().size.height - it.positionInRoot().y).roundToInt()
                        barTop.intValue = h
                        barScroll.limit = h.toFloat()
                    },
            )
        }
    }
}

@Composable
private fun Entry(route: Route, tabStates: SaveableStateHolder) {
    when (route) {
        Route.Tabs -> TabsScreen()
        is Route.Settings -> SettingsPageScreen(route.page)
        is Route.FlowLog -> FlowScreen(route.flow)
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
            SYNC_HISTORY -> SyncHistoryScreen(BackgroundSync::nextRunAt) { details -> BackgroundSyncSetting(details) }
            DEVELOPER -> {
                val context = LocalContext.current
                val rows = rememberSettingsRows(SettingsPage.DEVELOPER)
                val onSwitch = rememberSwitchEffects()
                val host = remember(rows, onSwitch, context) {
                    DeveloperHost(
                        rows = rows,
                        onSwitch = onSwitch,
                        onSyncNow = { BackgroundSync.runNow(context) },
                        onTestNotification = { BackgroundSync.notifyTest(context) },
                        onPreviewLiveUpdates = { LiveUpdates.preview(context) },
                        onPreviewUpdate = { kind ->
                            when (kind) {
                                UpdatePreviewKind.AVAILABLE -> PlayUpdate.preview(UpdatePill.Available)
                                UpdatePreviewKind.READY -> PlayUpdate.preview(UpdatePill.Ready)
                                UpdatePreviewKind.BLOCKED -> PlayUpdate.preview(null, blocked = true)
                            }
                        },
                    )
                }
                DeveloperScreen(host)
            }
            ACCOUNT -> AccountScreen()
            CONNECTED_APPS -> ConnectedAppsScreen()
            CONNECTION -> ConnectionScreen()
            UPDATES -> UpdatesScreen()
            INBOX -> InboxScreen()
            else -> {
                val f = featureById(route.id) ?: return Page(route.id, route.id) { ComingSoon(route.id) }
                if (f.fullScreen) return Box(Modifier.fillMaxSize().testTag("screen.${f.id}")) { f.content() }
                val nav = LocalNav.current
                val openDetail = remember(f.id, nav) { DetailOpener(f.id) { feature, item, title -> nav.push(Route.Detail(feature, item, title)) } }
                Page(f.label, f.id, f.actions) { padding ->
                    Box(Modifier.padding(top = padding.calculateTopPadding()).padding(horizontal = 8.dp)) {
                        CompositionLocalProvider(
                            LocalContentPadding provides PaddingValues(bottom = padding.calculateBottomPadding()),
                            LocalOpenDetail provides openDetail,
                        ) {
                            tabStates.SaveableStateProvider("tab.${f.id}") { f.content() }
                        }
                    }
                }
            }
        }
    }
}
