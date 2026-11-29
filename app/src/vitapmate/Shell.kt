package vitapmate

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.MutatePriority
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.ui.NavDisplay
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import vitapmate.data.Foreground
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.ui.DetailOpener
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.LocalOpenDetail
import vitapmate.ui.LocalTabReselect
import vitapmate.ui.NavBarSpace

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
    val tabs = navTabs
    val barScroll = rememberNavBarScrollState()
    val scope = rememberCoroutineScope()
    // Keeps each tab's saveable state (scroll, selections) while another tab is shown.
    val tabStates = rememberSaveableStateHolder()
    val reselect = remember { MutableSharedFlow<Unit>(extraBufferCapacity = 1) }
    val keys = nav.stack.map { it.key }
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
            MessOrExams.tick()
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
            tabPager.scrollToPage(activeTabIndex)
        } else if (!scrubbing && activeTabIndex != lastSyncedTab) {
            lastSyncedTab = activeTabIndex
            glideJob?.cancel()
            glideJob = scope.launch { tabPager.animateScrollToPage(activeTabIndex, animationSpec = TabSlideSpec) }
        }
    }

    val displayStack: List<DisplayEntry> = nav.stack.mapIndexed { i, r ->
        if (i == 0 && (r as? Route.Screen)?.id in tabs) DisplayEntry.Tabs else DisplayEntry.Single(r)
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
            NavBar(
                tabs = tabs.mapNotNull(::featureById),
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
                    scrubJob?.cancel()
                    scrubJob = null
                    scrubTarget.value = null
                    lastSyncedTab = target
                    tabs.getOrNull(target)?.let { id -> if (id != nav.tab) nav.goTab(id) }
                    glideJob?.cancel()
                    glideJob = scope.launch { tabPager.animateScrollToPage(target, animationSpec = TabSlideSpec) }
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
        is Route.FlowLog -> FlowScreen(route.flow)
        is Route.Detail -> {
            val detail = featureById(route.feature)?.detail ?: return Page(route.title, "detail") { ComingSoon(route.feature) }
            val nav = LocalNav.current
            Page(route.title, "detail.${route.feature}") { padding ->
                Box(Modifier.padding(top = padding.calculateTopPadding())) {
                    CompositionLocalProvider(
                        LocalContentPadding provides PaddingValues(bottom = padding.calculateBottomPadding()),
                        LocalOpenDetail provides DetailOpener(route.feature) { feature, item, title -> nav.push(Route.Detail(feature, item, title)) },
                    ) {
                        detail(route.item)
                    }
                }
            }
        }
        is Route.Screen -> when (route.id) {
            MORE -> MoreScreen()
            SETTINGS -> SettingsScreen()
            INSIGHTS_SETTING -> SettingsScreen(jump = "Insights")
            INSPECTOR -> InspectorScreen()
            ACTIVITY -> ActivityScreen()
            ACTIVITY_HISTORY -> ActivityScreen(showOlder = true)
            SYNC_HISTORY -> SyncHistoryScreen()
            DEVELOPER -> DeveloperScreen()
            ACCOUNT -> AccountScreen()
            CONNECTED_APPS -> ConnectedAppsScreen()
            CONNECTION -> ConnectionScreen()
            UPDATES -> UpdatesScreen()
            INBOX -> InboxScreen()
            else -> {
                val f = featureById(route.id) ?: return Page(route.id, route.id) { ComingSoon(route.id) }
                if (f.fullScreen) return Box(Modifier.fillMaxSize().testTag("screen.${f.id}")) { f.content() }
                val nav = LocalNav.current
                Page(f.label, f.id, f.actions) { padding ->
                    Box(Modifier.padding(top = padding.calculateTopPadding()).padding(horizontal = 8.dp)) {
                        CompositionLocalProvider(
                            LocalContentPadding provides PaddingValues(bottom = padding.calculateBottomPadding()),
                            LocalOpenDetail provides DetailOpener(f.id) { feature, item, title -> nav.push(Route.Detail(feature, item, title)) },
                        ) {
                            tabStates.SaveableStateProvider("tab.${f.id}") { f.content() }
                        }
                    }
                }
            }
        }
    }
}
