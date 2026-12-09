package vitapmate

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowLeft
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.data.AppScope
import vitapmate.data.AppStore
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.ui.AppTopBar
import vitapmate.ui.ClientNoticeBanner
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalOpenNotice
import vitapmate.ui.LocalOpenUpdateUrl
import vitapmate.ui.LocalRoute
import vitapmate.ui.Route
import vitapmate.ui.SETTINGS
import vitapmate.ui.featureRouteToPageScope
import vitapmate.ui.pausedFor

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
    Scaffold(
        Modifier.nestedScroll(scroll.nestedScrollConnection).testTag("screen.$tag"),
        topBar = {
            if (root) {
                TopAppBar(
                    title = { TabBarLead() },
                    actions = {
                        actions()
                        SemesterButton()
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
                val feature = tag != SETTINGS && featureById(tag) != null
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
        val clientConfig = AppStore.view.clientConfig
        val pagePaused = if (root) featureRouteToPageScope(tag)?.let { clientConfig.pausedFor(it) } else null
        val topNotice = if (root) {
            clientConfig.notices.firstOrNull()?.takeUnless { pagePaused != null && pagePaused.noticeId == it.id }
        } else {
            null
        }
        val openNotice = LocalOpenNotice.current
        val openUpdateUrl = LocalOpenUpdateUrl.current
        val updateUrl = topNotice?.let { notice ->
            notice.actionUrl?.takeIf { it.isNotBlank() }
                ?: clientConfig.update?.updateUrl?.takeIf { it.isNotBlank() }
                ?: clientConfig.pausedScopes.firstOrNull { it.noticeId == notice.id }?.updateUrl?.takeIf { it.isNotBlank() }
                ?: clientConfig.pausedScopes.firstNotNullOfOrNull { it.updateUrl?.takeIf(String::isNotBlank) }
        }
        Column(Modifier.fillMaxSize()) {
            if (topNotice != null) {
                Box(
                    Modifier.padding(
                        top = padding.calculateTopPadding(),
                        start = padding.calculateStartPadding(dir),
                        end = padding.calculateEndPadding(dir),
                    ),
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
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                        onUpdate = if (topNotice.belowBuild != null && updateUrl != null) {
                            { openUpdateUrl?.invoke(updateUrl) }
                        } else {
                            null
                        },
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
