package vitapmate.features.community

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshState
import androidx.compose.material3.pulltorefresh.pullToRefresh
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.composables.icons.lucide.ArrowLeft
import com.composables.icons.lucide.Globe
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Shapes
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.Wrench
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.core.CommunityPage
import vitapmate.core.CommunityProject
import vitapmate.core.GuideError
import vitapmate.core.LiveTopic
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.Foreground
import vitapmate.data.LocalPageVisible
import vitapmate.data.Problem
import vitapmate.data.ProblemKind
import vitapmate.data.attempt
import vitapmate.data.orNull
import vitapmate.data.rememberLive
import vitapmate.observability.flow
import vitapmate.ui.AppTheme
import vitapmate.ui.COMMUNITY
import vitapmate.ui.EmptyView
import vitapmate.ui.LocalNav
import vitapmate.ui.Page
import vitapmate.ui.ProblemView
import vitapmate.ui.ScrollToTopOnReselect
import vitapmate.ui.Skeleton
import vitapmate.ui.StatusBarIcons
import vitapmate.ui.readableOn
import vitapmate.ui.rememberGuide
import vitapmate.ui.rememberOpenLink
import vitapmate.ui.system.BadgeRole

private class CommunityState(
    val page: CommunityPage?,
    val problem: Problem?,
    val loading: Boolean,
    val refresh: () -> Unit,
)

@Composable
private fun rememberCommunityPage(draftCode: String?): CommunityState {
    if (draftCode == null) {
        val visible = LocalPageVisible.current
        val loaded = rememberGuide(Unit, { it.cachedCommunity() }) { core, f -> core.fetchCommunity(f) }
        var wasHidden by remember { mutableStateOf(false) }
        LaunchedEffect(visible) {
            if (!visible) {
                wasHidden = true
            } else if (wasHidden) {
                wasHidden = false
                loaded.retry()
            }
        }
        val change = if (visible) rememberLive(LiveTopic.COMMUNITY, loaded.value != null).value else 0
        LaunchedEffect(change) {
            if (change > 0) loaded.retry()
        }
        return CommunityState(loaded.value, loaded.problem, loaded.loading, loaded.retry)
    }

    var page by remember(draftCode) { mutableStateOf<CommunityPage?>(null) }
    var problem by remember(draftCode) { mutableStateOf<Problem?>(null) }
    var loading by remember(draftCode) { mutableStateOf(true) }
    var round by remember(draftCode) { mutableIntStateOf(0) }
    val resumes = Foreground.resumes
    LaunchedEffect(draftCode, round, resumes) {
        loading = true
        problem = null
        try {
            flow("community.draft") { f ->
                val core = orNull { AppCore.await() }
                if (core == null) {
                    if (page == null) {
                        problem = Problem(ProblemKind.OFFLINE, "Couldn't load page", "Check your internet connection and try again.", f, retryable = true, userInitiated = true, scope = null)
                    }
                    return@flow
                }
                attempt { withContext(Dispatchers.IO) { core.fetchCommunityDraft(f, draftCode) } }
                    .onSuccess { draft ->
                        if (draft != null) {
                            page = draft
                        } else {
                            page = null
                            problem = Problem(ProblemKind.UNEXPECTED, "This code doesn't work any more", "Ask for a fresh preview code in Discord and try again.", f, retryable = false, userInitiated = true, scope = null)
                        }
                    }
                    .onFailure { e ->
                        if (page != null) return@onFailure
                        problem = if (e is GuideError.NeedsUpdate) {
                            Problem(ProblemKind.UNEXPECTED, "Update the app", "This page needs a newer version of the app.", f, retryable = false, userInitiated = true, scope = null)
                        } else {
                            Problem(ProblemKind.OFFLINE, "Couldn't load page", "Check your internet connection and try again.", f, retryable = true, userInitiated = true, scope = null)
                        }
                    }
            }
        } finally {
            loading = false
        }
    }
    return CommunityState(page, problem, loading) { round++ }
}

internal const val COMMUNITY_DISCORD_URL = "https://discord.gg/rK95QpGSDw"

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun CommunityScreen(draftCode: String? = null, asTab: Boolean = false) {
    val state = rememberCommunityPage(draftCode)
    val page = state.page
    val openLink = rememberOpenLink()
    val discordUrl = COMMUNITY_DISCORD_URL
    val votes = rememberCommunityVotes(page = page, enabled = draftCode == null)
    val browse = rememberCommunityBrowse(page, votes)
    val opener = rememberProjectOpener(page = page, remember = draftCode == null, votes = votes)
    var pulling by remember { mutableStateOf(false) }
    LaunchedEffect(state.loading) {
        if (!state.loading) pulling = false
    }
    val onPull: () -> Unit = {
        pulling = true
        state.refresh()
    }

    val title = remember(page, draftCode) {
        val base = page?.title?.takeIf { it.isNotBlank() } ?: "Community projects"
        if (draftCode != null) "$base · Draft" else base
    }

    val emptyInvite = page != null && page.top == null && page.sections.isEmpty() && page.apply != null && discordUrl != null
    val hasHero = page != null && (page.top != null || emptyInvite)

    if (hasHero) {
        HeroCommunityScreen(
            page = page,
            title = title,
            emptyInvite = emptyInvite,
            refreshing = pulling && state.loading,
            onPull = onPull,
            onAdd = { discordUrl?.let(openLink) },
            opener = opener,
            votes = votes,
            browse = browse,
            showBack = draftCode != null || !asTab,
        )
    } else {
        Page(title, COMMUNITY) { padding ->
            when {
                page == null && state.problem != null -> {
                    Box(Modifier.fillMaxSize().padding(padding), Alignment.Center) {
                        ProblemView(state.problem, state.refresh.takeIf { state.problem.retryable }, busy = state.loading)
                    }
                }
                page == null -> {
                    CommunityLoading(Modifier.fillMaxSize().padding(padding))
                }
                page.sections.isEmpty() -> {
                    Box(Modifier.fillMaxSize().padding(padding), Alignment.Center) {
                        EmptyView(
                            icon = Lucide.Shapes,
                            title = "Nothing here yet",
                            message = "Projects made by students will show up here.",
                        )
                    }
                }
                else -> {
                    val pullState = rememberPullToRefreshState()
                    ScrollToTopOnReselect(browse.listState)
                    val largeText = LocalDensity.current.fontScale > 1.3f
                    CommunityPullBox(
                        refreshing = pulling && state.loading,
                        enabled = !browse.isBrowsing,
                        onRefresh = onPull,
                        pullState = pullState,
                        listState = browse.listState,
                        modifier = Modifier.fillMaxSize().padding(top = padding.calculateTopPadding()).testTag("community.list"),
                        indicatorModifier = { Modifier.align(Alignment.TopCenter) },
                    ) {
                        LazyColumn(
                            state = browse.listState,
                            modifier = Modifier.fillMaxSize().imePadding(),
                            contentPadding = PaddingValues(
                                bottom = padding.calculateBottomPadding() + 24.dp,
                            ),
                            verticalArrangement = Arrangement.spacedBy(COMMUNITY_SPACING),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            communityItems(page, browse, 10.dp, largeText, votes, opener, onAdd = { openLink(discordUrl) })
                        }
                    }
                }
            }
        }
    }
    opener.Sheet()
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun HeroCommunityScreen(
    page: CommunityPage,
    title: String,
    emptyInvite: Boolean,
    refreshing: Boolean,
    onPull: () -> Unit,
    onAdd: () -> Unit,
    opener: ProjectOpener,
    votes: CommunityVotes,
    browse: CommunityBrowse,
    showBack: Boolean,
) {
    val nav = LocalNav.current
    val scheme = MaterialTheme.colorScheme
    val darkTheme = AppTheme.colors.dark
    val density = LocalDensity.current
    val largeText = density.fontScale > 1.3f
    val listState = browse.listState
    val isBrowsing = browse.isBrowsing
    ScrollToTopOnReselect(listState)
    val pullState = rememberPullToRefreshState()
    val heroColors = rememberProjectColors(page.top?.tint)
    val heroOnFill = if (page.top != null) heroColors.onAccent else readableOn(scheme.primary, scheme.onPrimary)
    val scrollThresholdPx = with(density) { 210.dp.roundToPx() }
    val scrolledPastHero by remember(scrollThresholdPx) {
        derivedStateOf {
            listState.firstVisibleItemIndex > 0 || listState.firstVisibleItemScrollOffset > scrollThresholdPx
        }
    }
    val barPlain = isBrowsing || scrolledPastHero

    val darkStatusBarIcons = if (barPlain) !darkTheme else heroOnFill.luminance() < 0.5f
    if (LocalPageVisible.current) {
        StatusBarIcons(dark = darkStatusBarIcons)
    }

    val barBg by animateColorAsState(
        if (barPlain) scheme.background else Color.Transparent,
        label = "communityBarBg",
    )
    val barContent by animateColorAsState(
        if (barPlain) scheme.onSurface else heroOnFill,
        label = "communityBarContent",
    )
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    // Fixed 96 dp matches ShellPage's BarSpace so scrolling the bar away never shifts list padding.
    val bottomPad = navBottom + if (showBack) 24.dp else 120.dp

    Box(Modifier.fillMaxSize().background(scheme.background).testTag("screen.$COMMUNITY")) {
        CommunityPullBox(
            refreshing = refreshing,
            enabled = !isBrowsing,
            onRefresh = onPull,
            pullState = pullState,
            listState = listState,
            modifier = Modifier.fillMaxSize().testTag("community.list"),
            indicatorModifier = { Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(top = 56.dp) },
        ) {
            LazyColumn(
                state = listState,
                modifier = Modifier.fillMaxSize().imePadding(),
                contentPadding = PaddingValues(bottom = bottomPad),
                verticalArrangement = Arrangement.spacedBy(COMMUNITY_SPACING),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                val top = page.top
                if (top != null) {
                    if (!isBrowsing) {
                        item(key = "top:${top.id}") {
                            TopProject(
                                project = top,
                                votes = votes,
                                onDetails = { opener.details(top) },
                                onOpen = { opener.open(top) },
                                modifier = Modifier.animateItem(),
                            )
                        }
                    }
                    // Pinned at the very top while browsing, so the controls start below the top bar.
                    val browseInset = if (isBrowsing) statusTop + 56.dp + 4.dp else 0.dp
                    communityItems(page, browse, browseInset, largeText, votes, opener, onAdd)
                } else if (emptyInvite) {
                    item(key = "top:invite") {
                        TopInvite(onAdd = onAdd)
                    }
                    item(key = "invite:body") {
                        CenteredRow(Modifier.padding(top = 12.dp)) {
                            InviteEmptyBody()
                        }
                    }
                }
            }
        }

        Row(
            Modifier
                .fillMaxWidth()
                .background(barBg)
                .statusBarsPadding()
                .height(56.dp)
                .padding(horizontal = if (showBack) 4.dp else 20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (showBack) {
                IconButton(
                    onClick = nav::pop,
                    modifier = Modifier.size(48.dp).testTag("nav.back"),
                ) {
                    Icon(Lucide.ArrowLeft, "Back", tint = barContent)
                }
                Spacer(Modifier.width(4.dp))
            }
            Text(
                title,
                style = MaterialTheme.typography.titleLarge.copy(fontSize = 18.sp, fontWeight = FontWeight.SemiBold),
                color = barContent,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun InviteEmptyBody() {
    val scheme = MaterialTheme.colorScheme
    val outer = RoundedCornerShape(AppTheme.shapes.cornerRadius(26.dp))
    val inner = RoundedCornerShape(AppTheme.shapes.cornerRadius(8.dp))
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            "Nothing here yet",
            Modifier.padding(horizontal = 6.dp).semantics { heading() },
            style = MaterialTheme.typography.headlineSmall.copy(fontWeight = FontWeight.Bold),
            color = scheme.onSurface,
        )
        Text(
            "Projects made by students will show up here.",
            Modifier.padding(horizontal = 6.dp),
            style = MaterialTheme.typography.bodyLarge,
            color = scheme.onSurfaceVariant,
        )
        Spacer(Modifier.height(10.dp))
        Row(
            Modifier.fillMaxWidth().clip(outer),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            KindTile("Apps", Lucide.Smartphone, 0, inner, Modifier.weight(1f))
            KindTile("Websites", Lucide.Globe, 1, inner, Modifier.weight(1f))
            KindTile("Tools", Lucide.Wrench, 2, inner, Modifier.weight(1f))
        }
    }
}

@Composable
private fun KindTile(
    label: String,
    icon: ImageVector,
    variant: Int,
    shape: RoundedCornerShape,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val badgeShape = AppTheme.design.surface.badgeShape(BadgeRole.Hero, variant)
    Column(
        modifier
            .background(AppTheme.colors.card, shape)
            .padding(horizontal = 6.dp, vertical = 18.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            Modifier.size(64.dp).background(scheme.secondaryContainer, badgeShape).clearAndSetSemantics {},
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, null, Modifier.size(26.dp), tint = scheme.onSecondaryContainer)
        }
        Text(
            label,
            style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
            color = scheme.onSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Everything below the hero: the search and filters, then the results or the page as laid out. */
private fun LazyListScope.communityItems(
    page: CommunityPage,
    browse: CommunityBrowse,
    browseInset: Dp,
    largeText: Boolean,
    votes: CommunityVotes,
    opener: ProjectOpener,
    onAdd: () -> Unit,
) {
    if (browse.projects.isNotEmpty()) browseHeader(browse, browseInset)
    if (browse.isBrowsing) {
        browseResultItems(browse, votes, onDetails = opener::details, onOpen = opener::open)
        return
    }
    communitySectionItems(
        page = page,
        largeText = largeText,
        votes = votes,
        onDetails = opener::details,
        onOpen = opener::open,
    )
    page.apply?.let { apply ->
        item(key = "apply") {
            CenteredRow(Modifier.padding(top = 4.dp)) {
                AddProjectBox(apply = apply, onAdd = onAdd)
            }
        }
    }
    item(key = "note") {
        CenteredRow {
            StudentNote()
        }
    }
}

internal fun LazyListScope.communitySectionItems(
    page: CommunityPage,
    largeText: Boolean,
    votes: CommunityVotes,
    onDetails: (CommunityProject) -> Unit,
    onOpen: (CommunityProject) -> Unit,
) {
    page.sections.forEachIndexed { index, section ->
        section.title?.takeIf { it.isNotBlank() }?.let { headingText ->
            item(key = "section:$index:$headingText") {
                CenteredRow(Modifier.padding(start = 4.dp, top = 8.dp, end = 4.dp)) {
                    Text(
                        headingText,
                        style = MaterialTheme.typography.titleLarge.copy(fontSize = 20.sp, fontWeight = FontWeight.Bold),
                        color = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.semantics { heading() },
                    )
                }
            }
        }
        section.rows.forEach { row ->
            if (row.projects.size == 2 && !largeText) {
                val (left, right) = row.projects[0] to row.projects[1]
                item(key = "row:${left.id}:${right.id}") {
                    CenteredRow {
                        Row(
                            Modifier.fillMaxWidth().height(IntrinsicSize.Max),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            PictureCard(
                                project = left,
                                votes = votes,
                                onDetails = { onDetails(left) },
                                onOpen = { onOpen(left) },
                                modifier = Modifier.weight(1f).fillMaxHeight(),
                            )
                            PictureCard(
                                project = right,
                                votes = votes,
                                onDetails = { onDetails(right) },
                                onOpen = { onOpen(right) },
                                modifier = Modifier.weight(1f).fillMaxHeight(),
                            )
                        }
                    }
                }
            } else {
                row.projects.forEach { project ->
                    item(key = "card:${project.id}") {
                        CenteredRow {
                            WideCard(
                                project = project,
                                votes = votes,
                                onDetails = { onDetails(project) },
                                onOpen = { onOpen(project) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun CenteredRow(
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(
        Modifier
            .widthIn(max = 640.dp)
            .fillMaxWidth()
            .padding(horizontal = 14.dp)
            .then(modifier),
        content = content,
    )
}

@Composable
private fun CommunityLoading(modifier: Modifier = Modifier) {
    val cardShape = RoundedCornerShape(AppTheme.shapes.cornerRadius(26.dp))
    Column(
        modifier
            .widthIn(max = 640.dp)
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .testTag("community.loading"),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Skeleton(height = 180.dp, radius = 26.dp)
        repeat(2) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                repeat(2) {
                    Surface(Modifier.weight(1f), shape = cardShape, color = AppTheme.colors.card) {
                        Column {
                            Skeleton(height = 120.dp, radius = 0.dp)
                            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Skeleton(width = 96.dp, height = 16.dp, radius = 8.dp)
                                Skeleton(height = 11.dp, radius = 6.dp)
                                Skeleton(width = 84.dp, height = 11.dp, radius = 6.dp)
                                Spacer(Modifier.height(4.dp))
                                Skeleton(height = 48.dp, radius = 24.dp)
                            }
                        }
                    }
                }
            }
        }
    }
}

/**
 * Pull-to-refresh container that disables pulls while browsing and clears the indicator if a
 * TextField BringIntoView nested scroll leaves it stranded without a release fling.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun CommunityPullBox(
    refreshing: Boolean,
    enabled: Boolean,
    onRefresh: () -> Unit,
    pullState: PullToRefreshState,
    listState: LazyListState,
    modifier: Modifier = Modifier,
    indicatorModifier: BoxScope.() -> Modifier = { Modifier.align(Alignment.TopCenter) },
    content: @Composable BoxScope.() -> Unit,
) {
    LaunchedEffect(pullState, listState, refreshing, enabled) {
        snapshotFlow {
            pullState.distanceFraction > 0f && !refreshing && (!enabled || (!listState.isScrollInProgress && !pullState.isAnimating))
        }.collect { stuck ->
            if (stuck) pullState.animateToHidden()
        }
    }
    Box(
        modifier.pullToRefresh(
            isRefreshing = refreshing,
            state = pullState,
            enabled = enabled,
            onRefresh = onRefresh,
        ),
    ) {
        content()
        PullToRefreshDefaults.LoadingIndicator(
            state = pullState,
            isRefreshing = refreshing,
            modifier = indicatorModifier(),
        )
    }
}
