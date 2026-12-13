package vitapmate.features.community

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowUp
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.CommunityPage
import vitapmate.core.CommunityProject
import vitapmate.core.CoreError
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.Foreground
import vitapmate.data.LocalPageVisible
import vitapmate.data.attempt
import vitapmate.data.orNull
import vitapmate.observability.flow
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.readableOn
import vitapmate.ui.rememberHaptics
import vitapmate.ui.showToast
import vitapmate.ui.tappable

internal fun formatUpvoteCount(count: UInt): String {
    val n = count.toLong()
    return when {
        n < 1_000L -> n.toString()
        n < 10_000L -> {
            val tenths = n / 100L
            val whole = tenths / 10L
            val rem = tenths % 10L
            if (rem == 0L) "${whole}k" else "$whole.${rem}k"
        }
        else -> "${n / 1_000L}k"
    }
}

internal fun upvoteAccessibilityLabel(
    projectName: String,
    count: UInt,
    upvoted: Boolean,
    enabled: Boolean,
): String {
    val plural = if (count == 1u) "1 upvote" else "$count upvotes"
    return when {
        !enabled -> "$projectName, $plural"
        upvoted -> "Remove upvote from $projectName, $plural"
        else -> "Upvote $projectName, $plural"
    }
}

@Stable
internal class CommunityVotes(
    val canVote: Boolean,
    private val upvotedIds: () -> Set<String>,
    private val countOverrides: () -> Map<String, UInt>,
    private val busyIds: () -> Set<String>,
    private val onToggle: (CommunityProject) -> Unit,
) {
    fun isUpvoted(projectId: String): Boolean = canVote && projectId in upvotedIds()
    fun countOf(project: CommunityProject): UInt = countOverrides()[project.id] ?: project.upvotes
    fun isBusy(projectId: String): Boolean = projectId in busyIds()
    fun toggle(project: CommunityProject) = onToggle(project)
}

@Composable
internal fun rememberCommunityVotes(
    page: CommunityPage?,
    enabled: Boolean,
): CommunityVotes {
    val scope = rememberCoroutineScope()
    val haptics = rememberHaptics()
    val account = AppStore.view.account
    val resumes = Foreground.resumes
    val visible = LocalPageVisible.current
    var upvoted by remember(enabled) { mutableStateOf<Set<String>>(emptySet()) }
    var overrides by remember(enabled) { mutableStateOf<Map<String, UInt>>(emptyMap()) }
    var busy by remember(enabled) { mutableStateOf<Set<String>>(emptySet()) }

    // Load cached per-student votes immediately, then refresh quietly once on screen without prompting.
    LaunchedEffect(enabled, visible, account, resumes, page != null) {
        if (!enabled) {
            upvoted = emptySet()
            return@LaunchedEffect
        }
        val core = orNull { AppCore.await() } ?: return@LaunchedEffect
        val cached = orNull { withContext(Dispatchers.IO) { core.cachedCommunityUpvotes() } }.orEmpty()
        if (cached.isNotEmpty() || upvoted.isEmpty()) upvoted = cached.toSet()
        if (!visible) return@LaunchedEffect
        flow("community.my_upvotes") { f ->
            attempt { withContext(Dispatchers.IO) { core.fetchCommunityUpvotes(f) } }
                .onSuccess { ids -> upvoted = ids.toSet() }
        }
    }

    // Drop stale optimistic count overrides once a fresh page arrives, keeping in-flight ones.
    LaunchedEffect(page) {
        if (overrides.isNotEmpty()) {
            overrides = overrides.filterKeys { it in busy }
        }
    }

    fun toggle(project: CommunityProject) {
        if (!enabled || project.id in busy) return
        val id = project.id
        val prevUpvoted = id in upvoted
        val prevOverride = overrides[id]
        val currentCount = prevOverride ?: project.upvotes
        val nextUpvoted = !prevUpvoted
        haptics.toggle(nextUpvoted)
        val nextCount = if (nextUpvoted) currentCount + 1u else currentCount.coerceAtLeast(1u) - 1u

        upvoted = if (nextUpvoted) upvoted + id else upvoted - id
        overrides = overrides + (id to nextCount)
        busy = busy + id

        scope.launch {
            try {
                flow("community.upvote") { f ->
                    val core = orNull { AppCore.await() }
                    if (core == null) {
                        revert(id, prevUpvoted, prevOverride, { upvoted }, { upvoted = it }, { overrides }, { overrides = it })
                        showToast("Couldn't save upvote", "Please try again in a moment.")
                        return@flow
                    }
                    attempt { withContext(Dispatchers.IO) { core.toggleCommunityUpvote(f, id) } }
                        .onSuccess { res ->
                            upvoted = if (res.upvoted) upvoted + id else upvoted - id
                            overrides = overrides + (id to res.upvotes)
                        }
                        .onFailure { error ->
                            revert(id, prevUpvoted, prevOverride, { upvoted }, { upvoted = it }, { overrides }, { overrides = it })
                            showUpvoteError(error)
                        }
                }
            } finally {
                busy = busy - id
            }
        }
    }

    return remember(enabled, scope, haptics) {
        CommunityVotes(
            canVote = enabled,
            upvotedIds = { upvoted },
            countOverrides = { overrides },
            busyIds = { busy },
            onToggle = ::toggle,
        )
    }
}

private fun revert(
    id: String,
    prevUpvoted: Boolean,
    prevOverride: UInt?,
    getUpvoted: () -> Set<String>,
    setUpvoted: (Set<String>) -> Unit,
    getOverrides: () -> Map<String, UInt>,
    setOverrides: (Map<String, UInt>) -> Unit,
) {
    setUpvoted(if (prevUpvoted) getUpvoted() + id else getUpvoted() - id)
    setOverrides(if (prevOverride != null) getOverrides() + (id to prevOverride) else getOverrides() - id)
}

private fun showUpvoteError(error: Throwable) {
    when (error) {
        is CoreError.NotSignedIn ->
            showToast("Sign in first", "Sign in with your VTOP account to upvote projects.")
        is CoreError.RegnoNotShared ->
            showToast("Registration number needed", "Share your registration number to upvote projects.")
        is CoreError.Offline ->
            showToast("Couldn't save upvote", "Check your internet connection and try again.")
        is CoreError.NotInvited ->
            showToast("Can't upvote yet", error.reason.ifBlank { "Your account doesn't have access yet." })
        is CoreError.Other ->
            showToast("Couldn't upvote", error.reason.ifBlank { "Please try again in a moment." })
        else ->
            showToast("Couldn't upvote", "Please try again in a moment.")
    }
}

@Composable
internal fun HeroUpvotePill(
    project: CommunityProject,
    votes: CommunityVotes,
    fill: Color,
    onFill: Color,
    modifier: Modifier = Modifier,
) {
    val upvoted = votes.isUpvoted(project.id)
    val count = votes.countOf(project)
    val inactiveBg = remember(fill, onFill) { lerp(fill, onFill, 0.16f) }
    val activeBg = onFill
    val activeFg = remember(activeBg, fill) { readableOn(activeBg, fill) }
    UpvotePill(
        project = project,
        count = count,
        upvoted = upvoted,
        enabled = votes.canVote && !votes.isBusy(project.id),
        interactive = votes.canVote,
        onClick = { votes.toggle(project) },
        containerColor = inactiveBg,
        contentColor = onFill,
        activeContainerColor = activeBg,
        activeContentColor = activeFg,
        tag = "community.top.upvote.${project.id}",
        modifier = modifier.heightIn(min = 48.dp),
    )
}

@Composable
internal fun CardUpvotePill(
    project: CommunityProject,
    votes: CommunityVotes,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val colors = rememberProjectColors(project.tint)
    val upvoted = votes.isUpvoted(project.id)
    val count = votes.countOf(project)
    val activeBg = if (project.tint != null) colors.accent else scheme.primary
    val activeFg = if (project.tint != null) colors.onAccent else readableOn(scheme.primary, scheme.onPrimary)
    UpvotePill(
        project = project,
        count = count,
        upvoted = upvoted,
        enabled = votes.canVote && !votes.isBusy(project.id),
        interactive = votes.canVote,
        onClick = { votes.toggle(project) },
        containerColor = scheme.surfaceContainerHigh,
        contentColor = scheme.onSurfaceVariant,
        activeContainerColor = activeBg,
        activeContentColor = activeFg,
        tag = "community.upvote.${project.id}",
        modifier = modifier.heightIn(min = 48.dp),
    )
}

/** Compact floating pill overlaid in the top-right corner of 2-column picture cards, centered inside
 * a 48 dp touch box so narrow cards keep a full-width Open button while staying easy to tap. */
@Composable
internal fun OverlayUpvotePill(
    project: CommunityProject,
    votes: CommunityVotes,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val colors = rememberProjectColors(project.tint)
    val upvoted = votes.isUpvoted(project.id)
    val count = votes.countOf(project)
    val activeBg = if (project.tint != null) colors.accent else scheme.primary
    val activeFg = if (project.tint != null) colors.onAccent else readableOn(scheme.primary, scheme.onPrimary)
    val desc = remember(project.name, count, upvoted, votes.canVote) {
        upvoteAccessibilityLabel(project.name, count, upvoted, votes.canVote)
    }
    val bg by animateColorAsState(
        if (upvoted) activeBg else scheme.surfaceContainerHigh.copy(alpha = 0.92f),
        label = "overlayUpvoteBg",
    )
    val fg by animateColorAsState(
        if (upvoted) activeFg else scheme.onSurface,
        label = "overlayUpvoteFg",
    )
    val border = if (upvoted) null else BorderStroke(1.dp, scheme.outlineVariant.copy(alpha = 0.55f))
    val clickable = votes.canVote && !votes.isBusy(project.id)

    Box(
        modifier
            .defaultMinSize(minWidth = 48.dp, minHeight = 48.dp)
            .then(
                if (votes.canVote) {
                    Modifier.tappable(
                        onPress = { if (clickable) votes.toggle(project) },
                        label = if (upvoted) "Remove upvote" else "Upvote",
                        role = Role.Button,
                    )
                } else {
                    Modifier
                },
            )
            .clearAndSetSemantics { contentDescription = desc }
            .testTag("community.upvote.${project.id}"),
        contentAlignment = Alignment.TopEnd,
    ) {
        Surface(
            modifier = Modifier.padding(top = 8.dp, end = 8.dp),
            shape = CircleShape,
            color = bg,
            contentColor = fg,
            border = border,
        ) {
            Row(
                Modifier.padding(horizontal = 9.dp, vertical = 5.dp),
                horizontalArrangement = Arrangement.spacedBy(3.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Lucide.ArrowUp, null, Modifier.size(14.dp))
                Text(
                    formatUpvoteCount(count),
                    style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.Bold),
                    maxLines = 1,
                    softWrap = false,
                )
            }
        }
    }
}

@Composable
internal fun SheetUpvoteButton(
    project: CommunityProject,
    votes: CommunityVotes,
    modifier: Modifier = Modifier,
) {
    val upvoted = votes.isUpvoted(project.id)
    val count = votes.countOf(project)
    val desc = remember(project.name, count, upvoted, votes.canVote) {
        upvoteAccessibilityLabel(project.name, count, upvoted, votes.canVote)
    }
    val label = if (upvoted) "Upvoted · ${formatUpvoteCount(count)}" else "Upvote · ${formatUpvoteCount(count)}"
    Button(
        onPress = if (votes.canVote && !votes.isBusy(project.id)) ({ votes.toggle(project) }) else null,
        modifier = modifier
            .heightIn(min = 48.dp)
            .clearAndSetSemantics { contentDescription = desc }
            .testTag("community.sheet.upvote"),
        variant = if (upvoted) ButtonVariant.Primary else ButtonVariant.Tonal,
        prefix = Lucide.ArrowUp,
    ) {
        Text(label, maxLines = 1, softWrap = false)
    }
}

@Composable
private fun UpvotePill(
    project: CommunityProject,
    count: UInt,
    upvoted: Boolean,
    enabled: Boolean,
    interactive: Boolean,
    onClick: () -> Unit,
    containerColor: Color,
    contentColor: Color,
    activeContainerColor: Color,
    activeContentColor: Color,
    tag: String,
    modifier: Modifier = Modifier,
) {
    val bg by animateColorAsState(if (upvoted) activeContainerColor else containerColor, label = "upvoteBg")
    val fg by animateColorAsState(if (upvoted) activeContentColor else contentColor, label = "upvoteFg")
    val desc = remember(project.name, count, upvoted, interactive) {
        upvoteAccessibilityLabel(project.name, count, upvoted, interactive)
    }
    Surface(
        modifier = modifier
            .clip(CircleShape)
            .then(
                if (interactive) {
                    Modifier.tappable(
                        onPress = { if (enabled) onClick() },
                        label = if (upvoted) "Remove upvote" else "Upvote",
                        role = Role.Button,
                    )
                } else {
                    Modifier
                },
            )
            .clearAndSetSemantics { contentDescription = desc }
            .testTag(tag),
        shape = CircleShape,
        color = bg,
        contentColor = fg,
    ) {
        Row(
            Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(5.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Lucide.ArrowUp, null, Modifier.size(16.dp))
            Text(
                formatUpvoteCount(count),
                style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.Bold),
                maxLines = 1,
                softWrap = false,
            )
        }
    }
}
