package vitapmate

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowLeft
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.core.StatusFixAction
import vitapmate.data.AppScope
import vitapmate.data.AppStore
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.ui.AppTopBar
import vitapmate.ui.ClientNoticeBanner
import vitapmate.ui.INBOX
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalOpenNotice
import vitapmate.ui.LocalOpenUpdateUrl
import vitapmate.ui.LocalRoute
import vitapmate.ui.Route
import vitapmate.ui.SETTINGS
import vitapmate.ui.Space
import vitapmate.ui.pausedForRoute

val BarSpace = 96.dp

/** True for tabs inside the shell's horizontal pager, so neighbouring tabs keep the tab bar while sliding in. */
val LocalIsTabRoot = staticCompositionLocalOf { false }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShellPage(
    title: String,
    tag: String,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) {
    val nav = LocalNav.current
    // This page's own place, not the stack size: the tab root drawn under a back or neighbour in the pager keeps its tab header.
    val root = LocalIsTabRoot.current || (LocalRoute.current ?: nav.top) == nav.root
    // The tab bar follows the finger and stays where it's let go: the default snap pulled a
    // partly hidden bar (and the page under it) back down after a short scroll, a bounce.
    val scroll = if (root) TopAppBarDefaults.enterAlwaysScrollBehavior(snapAnimationSpec = null) else TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val clientConfig = AppStore.view.clientConfig
    // One status strip per screen: a paused page already shows its own banner from PageScaffold.
    val pagePaused = if (root) clientConfig.pausedForRoute(tag) else null
    val topNotice = if (root && pagePaused == null) clientConfig.notices.firstOrNull() else null
    val fold = remember(topNotice?.id) { NoticeFold() }
    Scaffold(
        Modifier.nestedScroll(fold).nestedScroll(scroll.nestedScrollConnection).testTag("screen.$tag"),
        topBar = {
            if (root) {
                TopAppBar(
                    title = { TabBarLead() },
                    actions = {
                        val tabs = rememberNavTabs()
                        actions()
                        SemesterButton()
                        if (tag != INBOX && INBOX !in tabs) ChangesButton { nav.push(Route.Screen(INBOX)) }
                        if (tag != SETTINGS) AccountButton(featureById(tag)) { nav.push(Route.Screen(SETTINGS)) }
                    },
                    scrollBehavior = scroll,
                    colors = TopAppBarDefaults.topAppBarColors(
                        containerColor = MaterialTheme.colorScheme.background,
                        scrolledContainerColor = MaterialTheme.colorScheme.background,
                    ),
                    modifier = Modifier.testTag("header"),
                )
            } else {
                val feature = tag != SETTINGS && extraTabFeatures.none { it.id == tag } && featureById(tag) != null
                AppTopBar(
                    title,
                    navigationIcon = {
                        IconButton(nav::pop, Modifier.testTag("nav.back")) { Icon(Lucide.ArrowLeft, "Back") }
                    },
                    actions = {
                        actions()
                        if (feature) {
                            SemesterButton()
                            AccountButton(featureById(tag)) { nav.push(Route.Screen(SETTINGS)) }
                        }
                    },
                    scrollBehavior = scroll,
                    titleContent = if (feature) ({ ActivityTitle(title) }) else null,
                )
            }
        },
        containerColor = MaterialTheme.colorScheme.background,
        contentWindowInsets = WindowInsets.statusBars.union(WindowInsets.displayCutout).only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top),
    ) { padding ->
        val dir = LocalLayoutDirection.current
        val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() +
            if (root) BarSpace else 16.dp
        val openNotice = LocalOpenNotice.current
        val openUpdateUrl = LocalOpenUpdateUrl.current
        // Only a notice whose own fix is an update offers one; a link or a neighbour's pause never does.
        val updateUrl = (topNotice?.fixAction as? StatusFixAction.Update)?.url?.takeIf { it.isNotBlank() }
        Column(Modifier.fillMaxSize()) {
            if (topNotice != null) {
                Box(
                    Modifier
                        .padding(
                            top = padding.calculateTopPadding(),
                            start = padding.calculateStartPadding(dir),
                            end = padding.calculateEndPadding(dir),
                        )
                        .clipToBounds()
                        .layout { measurable, constraints ->
                            val placeable = measurable.measure(constraints)
                            fold.height = placeable.height.toFloat()
                            val hidden = fold.offset.toInt().coerceIn(0, placeable.height)
                            layout(placeable.width, placeable.height - hidden) { placeable.place(0, -hidden) }
                        },
                ) {
                    ClientNoticeBanner(
                        notice = topNotice,
                        onDetails = { openNotice?.invoke(topNotice) },
                        onDismiss = if (topNotice.dismissible) {
                            {
                                AppScope.launch {
                                    attempt {
                                        coreFlow("notice.dismiss") { c, f -> c.dismissNotice(f, topNotice.id, topNotice.revision) }
                                    }
                                }
                            }
                        } else {
                            null
                        },
                        modifier = Modifier.padding(horizontal = Space.page, vertical = Space.xs),
                        onUpdate = updateUrl?.let { url -> { openUpdateUrl?.invoke(url) } },
                        queuedCount = (clientConfig.notices.size - 1).coerceAtLeast(0),
                    )
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                content(
                    PaddingValues(
                        start = padding.calculateStartPadding(dir),
                        top = if (topNotice != null) 0.dp else padding.calculateTopPadding(),
                        end = padding.calculateEndPadding(dir),
                        bottom = bottom,
                    ),
                )
            }
        }
    }
}

/**
 * Folds the root notice away 1:1 with the finger before the tab bar collapses, and unfolds it
 * only once the list underneath is back at its top, so the strip never fights the list's scroll.
 * Offsets are read in layout, so folding relayouts without recomposing.
 */
private class NoticeFold : NestedScrollConnection {
    /** Last measured strip height; the limit for [offset], not observed by anything. */
    var height = 0f
    var offset by mutableFloatStateOf(0f)

    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
        if (available.y >= 0f) return Offset.Zero
        val before = offset
        offset = (offset - available.y).coerceAtMost(height)
        return Offset(0f, before - offset)
    }

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (available.y <= 0f) return Offset.Zero
        val before = offset
        offset = (offset - available.y).coerceAtLeast(0f)
        return Offset(0f, before - offset)
    }
}
