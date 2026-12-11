package vitapmate.features.account

import androidx.compose.animation.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.BadgeCheck
import com.composables.icons.lucide.Bug
import com.composables.icons.lucide.CalendarClock
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.CircleDot
import com.composables.icons.lucide.Lightbulb
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MessageCircle
import com.composables.icons.lucide.MessageSquareText
import com.composables.icons.lucide.Plus
import com.composables.icons.lucide.Reply
import com.composables.icons.lucide.Unplug
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import vitapmate.core.CoreError
import vitapmate.core.FeedbackCategory
import vitapmate.core.FeedbackCreated
import vitapmate.core.FeedbackDiagnostics
import vitapmate.core.FeedbackInbox
import vitapmate.core.FeedbackSender
import vitapmate.core.FeedbackStatus
import vitapmate.core.FeedbackThread
import vitapmate.core.LiveTopic
import vitapmate.data.ServerFailure
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.data.rememberLive
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ChoiceChip
import vitapmate.ui.Chevron
import vitapmate.ui.Dot
import vitapmate.ui.EmptyView
import vitapmate.ui.FEEDBACK
import vitapmate.ui.FeedbackUnread
import vitapmate.ui.GroupItem
import vitapmate.ui.Haptics
import vitapmate.ui.ListGroup
import vitapmate.ui.LiveProblemBanner
import vitapmate.ui.Page
import vitapmate.ui.ProblemView
import vitapmate.ui.ProofProgress
import vitapmate.ui.ServerCalls
import vitapmate.ui.ServerLoad
import vitapmate.ui.Space
import vitapmate.ui.StatusChip
import vitapmate.ui.Tone
import vitapmate.ui.after
import vitapmate.ui.agoMs
import vitapmate.ui.heroCookie
import vitapmate.ui.neutralTone
import vitapmate.ui.ready
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberNow
import vitapmate.ui.showToast

private val feedbackCall = ServerCalls("feedback", "Feedback")

/** The student's threads and the calls on them; they run in the screen's scope, so leaving a conversation doesn't stop a reply. */
@Stable
internal class FeedbackServer(private val scope: CoroutineScope, private val haptics: Haptics) {
    var phase by mutableStateOf<ServerLoad<FeedbackInbox>>(ServerLoad.Loading)
        private set

    /** The student said "Not now" to sharing their registration number. */
    var notShared by mutableStateOf(false)
        private set
    var sending by mutableStateOf(false)
        private set
    private var loading: Job? = null

    fun load() {
        // Only the newest answer counts: an older one could bring back what a reply just changed.
        loading?.cancel()
        loading = scope.launch {
            val result = feedbackCall("load") { c, f -> c.feedbackList(f) }
            notShared = (result.exceptionOrNull() as? ServerFailure)?.cause is CoreError.RegnoNotShared
            phase = phase.after(result)
            result.onSuccess { FeedbackUnread.update(it.unreadCount.toInt()) }
        }
    }

    fun retry() {
        phase = ServerLoad.Loading
        notShared = false
        load()
    }

    /** Quiet: it follows from opening a thread. If it fails, the next load shows the thread unread again. */
    fun markRead(threadId: String) {
        val inbox = phase.ready ?: return
        val threads = inbox.threads.map { if (it.id == threadId) it.copy(unread = false) else it }
        val unread = threads.count { it.unread }
        phase = ServerLoad.Ready(inbox.copy(unreadCount = unread.toUInt(), threads = threads))
        FeedbackUnread.update(unread)
        scope.launch { orNull { coreFlow("feedback.mark_read") { c, f -> c.feedbackMarkRead(f, threadId) } } }
    }

    fun reply(thread: FeedbackThread, text: String, onSent: () -> Unit) = send {
        feedbackCall("reply") { c, f -> c.feedbackReply(f, thread.id, text) }.onSuccess {
            onSent()
            if (thread.status == FeedbackStatus.RESOLVED) showToast("Feedback reopened", "The developer will see your reply.")
        }
    }

    fun create(draft: FeedbackDraft, diagnostics: FeedbackDiagnostics, onSent: (FeedbackCreated) -> Unit, onFailed: (String?) -> Unit) = send {
        feedbackCall("create") { c, f -> c.feedbackCreate(f, draft.category, draft.title.trim(), draft.body.trim(), diagnostics, draft.includeLogs) }
            .onSuccess(onSent)
            .onFailure { onFailed((it as? ServerFailure)?.problem?.message) }
    }

    private fun send(call: suspend () -> Result<*>) {
        if (sending) return
        sending = true
        scope.launch {
            try {
                call().onSuccess { haptics.confirm(); load() }.onFailure { haptics.reject() }
            } finally {
                sending = false
            }
        }
    }
}

@Composable
fun FeedbackScreen(
    appVersion: String = "",
    buildCode: Long = 0L,
    platformName: String = "Android",
    osVersion: String = "",
) {
    val scope = rememberCoroutineScope()
    val haptics = rememberHaptics()
    val server = remember(scope, haptics) { FeedbackServer(scope, haptics) }
    var openId by rememberSaveable { mutableStateOf<String?>(null) }
    var filter by remember { mutableStateOf<FeedbackCategory?>(null) }
    var writing by rememberSaveable { mutableStateOf(false) }
    // Kept while the sheet is closed, so a stray swipe loses no text.
    var draft by rememberSaveable(stateSaver = FeedbackDraft.Saver) { mutableStateOf(FeedbackDraft()) }
    val inboxScroll = rememberLazyListState()

    LaunchedEffect(server) { server.load() }
    val ready = server.phase is ServerLoad.Ready
    val change by rememberLive(LiveTopic.FEEDBACK, ready)
    // Only once loaded: until then the first load is still running, or waits for the student's answer.
    LaunchedEffect(change) { if (change > 0 && server.phase is ServerLoad.Ready) server.load() }

    val open = server.phase.ready?.threads?.firstOrNull { it.id == openId }?.takeUnless { server.notShared }
    LaunchedEffect(open?.id, open?.unread) { if (open?.unread == true) server.markRead(open.id) }

    val slide = MaterialTheme.motionScheme.defaultSpatialSpec<IntOffset>()
    AnimatedContent(
        open,
        transitionSpec = {
            val opening = targetState != null
            ContentTransform(
                targetContentEnter = slideInHorizontally(slide) { if (opening) it else -it / 4 },
                initialContentExit = slideOutHorizontally(slide) { if (opening) -it / 4 else it },
                targetContentZIndex = if (opening) 1f else 0f,
            )
        },
        contentKey = { it?.id },
        label = "feedback",
    ) { thread ->
        if (thread == null) {
            FeedbackInboxPage(server, filter, { filter = it }, inboxScroll, onNew = { writing = true }, onOpen = { openId = it.id })
        } else {
            FeedbackConversation(thread, server, onBack = { openId = null })
        }
    }

    if (writing) {
        NewFeedbackSheet(
            draft = draft,
            onDraft = { draft = it },
            server = server,
            device = FeedbackDiagnostics(appVersion, buildCode, "", platformName, osVersion),
            onSent = { created ->
                writing = false
                draft = FeedbackDraft()
                filter = null
                // The conversation opens once the reload brings the new thread.
                openId = created.id
                showToast("Feedback sent · #${created.shortId}", "The developer's reply will show up here.")
            },
            onDismiss = { writing = false },
        )
    }
}

@Composable
private fun FeedbackInboxPage(
    server: FeedbackServer,
    filter: FeedbackCategory?,
    onFilter: (FeedbackCategory?) -> Unit,
    scroll: LazyListState,
    onNew: () -> Unit,
    onOpen: (FeedbackThread) -> Unit,
) {
    val now by rememberNow()
    Page("Feedback", FEEDBACK) { padding ->
        LazyColumn(Modifier.fillMaxSize(), state = scroll, contentPadding = padding) {
            val phase = server.phase
            when {
                server.notShared -> item { RegnoNotSharedGate(server::retry) }
                phase is ServerLoad.Failed -> item { ProblemView(phase.problem, onRetry = server::retry, Modifier.fillMaxWidth()) }
                phase is ServerLoad.Ready -> {
                    item { LiveProblemBanner(LiveTopic.FEEDBACK, server::load) }
                    item { FeedbackHero(phase.value.registrationNumber, onNew) }
                    threads(phase.value.threads, filter, onFilter, now, onOpen)
                }
                else -> item { ProofProgress(Modifier.testTag("feedback.loading")) }
            }
        }
    }
}

private fun LazyListScope.threads(
    all: List<FeedbackThread>,
    filter: FeedbackCategory?,
    onFilter: (FeedbackCategory?) -> Unit,
    now: Long,
    onOpen: (FeedbackThread) -> Unit,
) {
    if (all.isEmpty()) {
        item {
            EmptyView(Lucide.MessageSquareText, "No feedback yet", Modifier.fillMaxWidth(), "Found a bug or have an idea? Send it and follow the reply here.")
        }
        return
    }
    item { CategoryFilters(filter, onFilter) }
    val shown = all.filter { filter == null || it.category == filter }
    item {
        if (shown.isEmpty()) {
            EmptyView(filter?.icon ?: Lucide.MessageSquareText, "Nothing here yet", Modifier.fillMaxWidth(), "Feedback of this kind will show up here.")
        } else {
            ListGroup(null) { shown.forEach { ThreadRow(it, now) { onOpen(it) } } }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FeedbackHero(registrationNumber: String, onNew: () -> Unit) {
    val accent = AppTheme.tones.accentTone
    Column(
        Modifier.padding(horizontal = Space.page, vertical = Space.md).fillMaxWidth().clip(AppTheme.shapes.extraLarge)
            .background(accent.subtle).heroCookie().testTag("feedback.hero").padding(Space.lg),
    ) {
        StatusChip("$registrationNumber · Verified", accent, icon = Lucide.BadgeCheck, solid = true)
        Text(
            "Private channel with the Vitap Mate developer. Replies show up here.",
            Modifier.padding(top = Space.md, bottom = Space.lg),
            style = MaterialTheme.typography.bodyMedium,
            color = accent.onSubtle,
        )
        Button(onNew, Modifier.fillMaxWidth().testTag("feedback.new"), prefix = Lucide.Plus) { Text("New feedback") }
    }
}

@Composable
private fun CategoryFilters(selected: FeedbackCategory?, onSelect: (FeedbackCategory?) -> Unit) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = Space.page),
        horizontalArrangement = Arrangement.spacedBy(Space.sm),
    ) {
        (listOf(null) + FeedbackCategory.entries).forEach { category ->
            val on = category == selected
            ChoiceChip(
                on,
                { onSelect(category) },
                category?.plural ?: "All",
                Modifier.testTag("feedback.filter.${category?.name?.lowercase() ?: "all"}"),
                icon = if (on) Lucide.Check else null,
            )
        }
    }
}

@Composable
private fun ThreadRow(thread: FeedbackThread, now: Long, onClick: () -> Unit) {
    val accent = AppTheme.tones.accentTone
    val preview = if (thread.lastSender == FeedbackSender.STUDENT) "You: ${thread.lastMessagePreview}" else thread.lastMessagePreview
    GroupItem(
        thread.title,
        "feedback.thread.${thread.shortId}",
        thread.category.icon,
        preview,
        onClick = onClick,
        trailing = {
            if (thread.unread) Dot(Modifier.semantics { contentDescription = "New reply" }, size = 10.dp, color = accent.base) else Chevron()
        },
        below = {
            Row(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalAlignment = Alignment.CenterVertically) {
                FeedbackStatusChip(thread.status)
                Text(
                    agoMs(thread.updatedAt * 1000, now),
                    style = MaterialTheme.typography.labelMedium,
                    color = if (thread.unread) accent.onSubtle else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        highlight = thread.unread,
        iconShape = thread.category.shape,
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun RegnoNotSharedGate(onShare: () -> Unit) {
    val tones = AppTheme.tones
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier.padding(horizontal = Space.page, vertical = Space.md).fillMaxWidth().clip(AppTheme.shapes.extraLarge)
            .background(AppTheme.colors.card).testTag("feedback.gate").padding(Space.xl),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(72.dp).background(tones.accent, MaterialShapes.Cookie7Sided.toShape()), Alignment.Center) {
            Icon(Lucide.MessageSquareText, null, Modifier.size(30.dp), tint = tones.onAccent)
        }
        Text(
            "Talk to the person who builds Vitap Mate",
            Modifier.padding(top = Space.lg).semantics { heading() },
            style = MaterialTheme.typography.headlineSmallEmphasized,
            color = scheme.onSurface,
            textAlign = TextAlign.Center,
        )
        Text(
            "Share your registration number so replies reach your account. Your messages go to the developer's private Discord channel; other students can't see them.",
            Modifier.padding(top = Space.sm, bottom = Space.xl),
            style = MaterialTheme.typography.bodyMedium,
            color = scheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        Button(onShare, Modifier.fillMaxWidth().testTag("feedback.share")) { Text("Share registration number") }
    }
}

@Composable
internal fun FeedbackStatusChip(status: FeedbackStatus) {
    val tones = AppTheme.tones
    val (label, tone, icon) = when (status) {
        FeedbackStatus.OPEN -> Triple<String, Tone, ImageVector>("Open", neutralTone, Lucide.CircleDot)
        FeedbackStatus.REPLIED -> Triple("Replied", tones.accentTone, Lucide.Reply)
        FeedbackStatus.PLANNED -> Triple("Planned", tones.warning, Lucide.CalendarClock)
        FeedbackStatus.RESOLVED -> Triple("Resolved", tones.success, Lucide.Check)
    }
    StatusChip(label, tone, icon = icon)
}

internal val FeedbackCategory.label: String
    get() = when (this) {
        FeedbackCategory.BUG -> "Bug report"
        FeedbackCategory.FEATURE -> "Feature idea"
        FeedbackCategory.VTOP -> "VTOP broke"
        FeedbackCategory.OTHER -> "Other"
    }

private val FeedbackCategory.plural: String
    get() = when (this) {
        FeedbackCategory.BUG -> "Bugs"
        FeedbackCategory.FEATURE -> "Ideas"
        FeedbackCategory.VTOP -> "VTOP"
        FeedbackCategory.OTHER -> "Other"
    }

internal val FeedbackCategory.icon: ImageVector
    get() = when (this) {
        FeedbackCategory.BUG -> Lucide.Bug
        FeedbackCategory.FEATURE -> Lucide.Lightbulb
        FeedbackCategory.VTOP -> Lucide.Unplug
        FeedbackCategory.OTHER -> Lucide.MessageCircle
    }

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
private val FeedbackCategory.shape: Shape
    @Composable get() = when (this) {
        FeedbackCategory.BUG -> MaterialShapes.Sunny
        FeedbackCategory.FEATURE -> MaterialShapes.Cookie9Sided
        FeedbackCategory.VTOP -> MaterialShapes.Cookie7Sided
        FeedbackCategory.OTHER -> MaterialShapes.Clover4Leaf
    }.toShape()
