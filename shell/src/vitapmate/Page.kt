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
import vitapmate.ui.AppTopBar
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalRoute
import vitapmate.ui.Route
import vitapmate.ui.SETTINGS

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
        Box {
            content(
                PaddingValues(
                    start = padding.calculateStartPadding(dir),
                    top = padding.calculateTopPadding(),
                    end = padding.calculateEndPadding(dir),
                    bottom = bottom,
                ),
            )
        }
    }
}
