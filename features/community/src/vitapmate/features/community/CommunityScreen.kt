package vitapmate.features.community

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Shapes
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
import vitapmate.data.Problem
import vitapmate.data.ProblemKind
import vitapmate.data.attempt
import vitapmate.data.orNull
import vitapmate.data.rememberLive
import vitapmate.observability.flow
import vitapmate.ui.AppTheme
import vitapmate.ui.COMMUNITY
import vitapmate.ui.EmptyView
import vitapmate.ui.Page
import vitapmate.ui.ProblemView
import vitapmate.ui.Skeleton
import vitapmate.ui.rememberGuide
import vitapmate.ui.rememberOpenLink
import vitapmate.ui.safeDiscordUrl

private class CommunityState(
    val page: CommunityPage?,
    val problem: Problem?,
    val loading: Boolean,
    val refresh: () -> Unit,
)

@Composable
private fun rememberCommunityPage(draftCode: String?): CommunityState {
    if (draftCode == null) {
        val loaded = rememberGuide(Unit, { it.cachedCommunity() }) { core, f -> core.fetchCommunity(f) }
        val change by rememberLive(LiveTopic.COMMUNITY, loaded.value != null)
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

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun CommunityScreen(draftCode: String? = null) {
    val state = rememberCommunityPage(draftCode)
    val page = state.page
    val openLink = rememberOpenLink()
    val discordUrl = safeDiscordUrl(AppStore.view.discordUrl)
    val opener = rememberProjectOpener(page = page, remember = draftCode == null)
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
            page.top == null && page.sections.isEmpty() -> {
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
                val listState = rememberLazyListState()
                val largeText = LocalDensity.current.fontScale > 1.3f
                PullToRefreshBox(
                    isRefreshing = pulling && state.loading,
                    onRefresh = onPull,
                    modifier = Modifier.fillMaxSize().padding(top = padding.calculateTopPadding()).testTag("community.list"),
                    state = pullState,
                    indicator = { PullToRefreshDefaults.LoadingIndicator(pullState, pulling && state.loading, Modifier.align(Alignment.TopCenter)) },
                ) {
                    LazyColumn(
                        state = listState,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(
                            top = 10.dp,
                            bottom = padding.calculateBottomPadding() + 24.dp,
                        ),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        page.top?.let { top ->
                            item(key = "top:${top.id}") {
                                CenteredRow {
                                    WideCard(
                                        project = top,
                                        onDetails = { opener.details(top) },
                                        onOpen = { opener.open(top) },
                                    )
                                }
                            }
                        }
                        communitySectionItems(
                            page = page,
                            largeText = largeText,
                            onDetails = opener::details,
                            onOpen = opener::open,
                        )
                        val apply = page.apply
                        if (apply != null && discordUrl != null) {
                            item(key = "apply") {
                                CenteredRow(Modifier.padding(top = 4.dp)) {
                                    AddProjectBox(apply = apply, onAdd = { openLink(discordUrl) })
                                }
                            }
                        }
                        item(key = "note") {
                            CenteredRow {
                                StudentNote()
                            }
                        }
                    }
                }
            }
        }
    }
    opener.Sheet()
}

internal fun LazyListScope.communitySectionItems(
    page: CommunityPage,
    largeText: Boolean,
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
                                onDetails = { onDetails(left) },
                                onOpen = { onOpen(left) },
                                modifier = Modifier.weight(1f).fillMaxHeight(),
                            )
                            PictureCard(
                                project = right,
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
            .fillMaxWidth()
            .widthIn(max = 640.dp)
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
