package vitapmate.features.account

import androidx.compose.animation.*
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.*
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.dp
import androidx.navigationevent.NavigationEventInfo
import androidx.navigationevent.compose.NavigationBackHandler
import androidx.navigationevent.compose.rememberNavigationEventState
import com.composables.icons.lucide.ArrowLeft
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.FileText
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.SendHorizontal
import com.composables.icons.lucide.ShieldCheck
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.TriangleAlert
import kotlinx.coroutines.launch
import vitapmate.core.FeedbackCategory
import vitapmate.core.FeedbackCreated
import vitapmate.core.FeedbackDiagnostics
import vitapmate.core.FeedbackMessage
import vitapmate.core.FeedbackSender
import vitapmate.core.FeedbackStatus
import vitapmate.core.FeedbackThread
import vitapmate.core.LiveTopic
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.ui.AppSheet
import vitapmate.ui.AppSwitch
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.Callout
import vitapmate.ui.ChoiceChip
import vitapmate.ui.IconAction
import vitapmate.ui.LiveProblemBanner
import vitapmate.ui.Space
import vitapmate.ui.StatusChip
import vitapmate.ui.agoMs
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.rememberAppSheetState
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberNow
import vitapmate.ui.rememberSyncedTextFieldState
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.title

/** The server's limits (`MAX_TITLE`, `MAX_FEEDBACK_BODY`). */
private const val TITLE_MAX = 120
private const val BODY_MAX = 2000

internal data class FeedbackDraft(
    val category: FeedbackCategory = FeedbackCategory.BUG,
    val title: String = "",
    val body: String = "",
    val includeLogs: Boolean = false,
) {
    companion object {
        val Saver = listSaver<FeedbackDraft, String>(
            { listOf(it.category.name, it.title, it.body, "${it.includeLogs}") },
            { FeedbackDraft(FeedbackCategory.valueOf(it[0]), it[1], it[2], it[3].toBoolean()) },
        )
    }
}

/** One thread as a chat. It has its own bar: back goes to the inbox, not off the screen. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun FeedbackConversation(thread: FeedbackThread, server: FeedbackServer, onBack: () -> Unit) {
    NavigationBackHandler(rememberNavigationEventState(NavigationEventInfo.None), onBackCompleted = onBack)
    val now by rememberNow()
    val list = rememberLazyListState()
    // The list is reversed: 0 is the newest message. A reply, theirs or mine, comes into view.
    val newest = thread.messages.lastOrNull()?.id
    LaunchedEffect(newest) { list.animateScrollToItem(0) }
    val bar = TopAppBarDefaults.topAppBarColors(
        containerColor = MaterialTheme.colorScheme.background,
        scrolledContainerColor = MaterialTheme.colorScheme.background,
    )
    Scaffold(
        Modifier.testTag("screen.feedback.thread"),
        topBar = {
            Column {
                TopAppBar(
                    title = { Text("Feedback #${thread.shortId}", maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    navigationIcon = { IconButton(onBack, Modifier.testTag("feedback.back")) { Icon(Lucide.ArrowLeft, "Back to Feedback") } },
                    colors = bar,
                )
                AppTheme.design.surface.TopBarDecoration(Modifier.fillMaxWidth())
            }
        },
        bottomBar = { ReplyBar(thread, server) },
        containerColor = MaterialTheme.colorScheme.background,
        contentWindowInsets = WindowInsets.statusBars.union(WindowInsets.displayCutout).only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top),
    ) { padding ->
        LazyColumn(
            Modifier.fillMaxSize().padding(padding),
            state = list,
            contentPadding = PaddingValues(horizontal = Space.page, vertical = Space.md),
            reverseLayout = true,
            verticalArrangement = Arrangement.spacedBy(Space.md, Alignment.Top),
        ) {
            items(thread.messages.asReversed(), key = { it.id }) { Bubble(it, now) }
            if (thread.messageCount.toInt() > thread.messages.size) item("older") {
                Text(
                    "Showing latest ${thread.messages.size} of ${thread.messageCount} messages",
                    Modifier.fillMaxWidth(),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
            item("header") { ThreadHeader(thread) }
            item("live") { LiveProblemBanner(LiveTopic.FEEDBACK, server::load) }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ThreadHeader(thread: FeedbackThread) {
    Column(
        Modifier.fillMaxWidth().clip(AppTheme.shapes.extraLarge).background(AppTheme.colors.card).testTag("feedback.thread.header").padding(Space.lg),
        verticalArrangement = Arrangement.spacedBy(Space.md),
    ) {
        Text(thread.title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLargeEmphasized, color = MaterialTheme.colorScheme.onSurface)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalArrangement = Arrangement.spacedBy(Space.sm)) {
            FeedbackStatusChip(thread.status)
            StatusChip(thread.category.label, neutralTone, icon = thread.category.icon)
            StatusChip("#${thread.shortId}", neutralTone)
            if (thread.logsAttached) StatusChip("Logs attached", neutralTone, icon = Lucide.FileText)
        }
        thread.diagnostics?.let { SentDiagnostics(it) }
    }
}

@Composable
private fun SentDiagnostics(diagnostics: FeedbackDiagnostics) {
    var open by remember { mutableStateOf(false) }
    val turn by animateFloatAsState(if (open) 180f else 0f, MaterialTheme.motionScheme.defaultSpatialSpec())
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth().clip(AppTheme.shapes.large).background(scheme.surfaceContainerHigh)) {
        Row(
            Modifier.fillMaxWidth().clickable(onClickLabel = if (open) "Hide" else "Show", role = Role.Button) { open = !open }
                .testTag("feedback.diagnostics").heightIn(min = 48.dp).padding(horizontal = Space.md),
            horizontalArrangement = Arrangement.spacedBy(Space.sm),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Lucide.Smartphone, null, Modifier.size(18.dp), tint = scheme.onSurfaceVariant)
            Text("App diagnostics", Modifier.weight(1f), style = MaterialTheme.typography.labelLarge, color = scheme.onSurface)
            Icon(Lucide.ChevronDown, null, Modifier.size(18.dp).rotate(turn), tint = scheme.onSurfaceVariant)
        }
        AnimatedVisibility(open) {
            DiagnosticsFacts(diagnostics, Modifier.padding(start = Space.md, end = Space.md, bottom = Space.md))
        }
    }
}

@Composable
private fun DiagnosticsFacts(diagnostics: FeedbackDiagnostics, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val build = if (diagnostics.buildCode > 0) " (${diagnostics.buildCode})" else ""
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
        listOf(
            "App version" to diagnostics.appVersion + build,
            "VTOP connection" to diagnostics.route,
            "Platform" to diagnostics.platform,
            "System" to diagnostics.osVersion,
        ).filter { (_, value) -> value.isNotBlank() }.forEach { (name, value) ->
            Row(horizontalArrangement = Arrangement.spacedBy(Space.md)) {
                Text(name, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
                Text(value, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall.nums(), color = scheme.onSurface, textAlign = TextAlign.End)
            }
        }
        Row(Modifier.padding(top = Space.xs), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            val safe = AppTheme.tones.success
            Icon(Lucide.ShieldCheck, null, Modifier.size(14.dp), tint = safe.base)
            Text("No passwords, cookies, or VTOP data.", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun Bubble(message: FeedbackMessage, now: Long) {
    val mine = message.sender == FeedbackSender.STUDENT
    val scheme = MaterialTheme.colorScheme
    val shapes = AppTheme.shapes
    val round = shapes.cornerRadius(20.dp)
    val tail = shapes.cornerRadius(6.dp)
    Column(
        Modifier.fillMaxWidth().padding(start = if (mine) 48.dp else 0.dp, end = if (mine) 0.dp else 48.dp),
        horizontalAlignment = if (mine) Alignment.End else Alignment.Start,
        verticalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        if (!mine) StatusChip("Vitap Mate", AppTheme.tones.accentTone, solid = true)
        Box(
            Modifier.widthIn(max = 420.dp)
                .background(
                    if (mine) scheme.primaryContainer else AppTheme.colors.card,
                    RoundedCornerShape(round, round, if (mine) tail else round, if (mine) round else tail),
                )
                .padding(horizontal = 14.dp, vertical = 10.dp),
        ) {
            SelectionContainer {
                Text(message.body, style = MaterialTheme.typography.bodyLarge, color = if (mine) scheme.onPrimaryContainer else scheme.onSurface)
            }
        }
        Text(
            agoMs(message.createdAt * 1000, now),
            Modifier.padding(horizontal = Space.xs),
            style = MaterialTheme.typography.labelSmall,
            color = scheme.onSurfaceVariant,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ReplyBar(thread: FeedbackThread, server: FeedbackServer) {
    var text by rememberSaveable(thread.id) { mutableStateOf("") }
    val scheme = MaterialTheme.colorScheme
    val fill = scheme.surfaceContainerHigh
    Row(
        Modifier.fillMaxWidth().background(scheme.background)
            .windowInsetsPadding(WindowInsets.ime.union(WindowInsets.navigationBars).union(WindowInsets.displayCutout).only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))
            .padding(horizontal = Space.page, vertical = Space.sm),
        horizontalArrangement = Arrangement.spacedBy(Space.sm),
        verticalAlignment = Alignment.Bottom,
    ) {
        TextField(
            rememberSyncedTextFieldState(text) { text = it },
            Modifier.weight(1f).testTag("feedback.reply"),
            enabled = !server.sending,
            placeholder = { Text(if (thread.status == FeedbackStatus.RESOLVED) "Reply to reopen" else "Reply") },
            inputTransformation = InputTransformation.maxLengthReject(BODY_MAX),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            lineLimits = TextFieldLineLimits.MultiLine(1, 5),
            shape = AppTheme.shapes.extraLargeIncreased,
            colors = TextFieldDefaults.colors(
                focusedContainerColor = fill,
                unfocusedContainerColor = fill,
                disabledContainerColor = fill,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                disabledIndicatorColor = Color.Transparent,
            ),
        )
        IconAction(
            if (text.isBlank() || server.sending) null else { { server.reply(thread, text) { text = "" } } },
            "Send reply",
            Modifier.padding(bottom = 6.dp).testTag("feedback.send"),
            kind = IconActionKind.Filled,
        ) {
            if (server.sending) LoadingIndicator(Modifier.size(24.dp)) else Icon(Lucide.SendHorizontal, null, Modifier.size(20.dp))
        }
    }
}

/** [device] is what this phone would attach, but for the route, which Rust says here. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun NewFeedbackSheet(
    draft: FeedbackDraft,
    onDraft: (FeedbackDraft) -> Unit,
    server: FeedbackServer,
    device: FeedbackDiagnostics,
    onSent: (FeedbackCreated) -> Unit,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val sheet = rememberAppSheetState { it != SheetValue.Hidden || !server.sending }
    // Sent, and the sheet is sliding away: a second tap would send it again.
    var sent by remember { mutableStateOf(false) }
    var tried by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    val route by produceState("") {
        value = orNull { coreFlow("feedback.route") { c, f -> c.routeStatus(f).chosen.title() } } ?: "Unknown"
    }
    val diagnostics = device.copy(route = route)
    val submit = {
        tried = true
        failure = null
        if (draft.title.isNotBlank() && draft.body.isNotBlank()) {
            server.create(
                draft,
                diagnostics,
                onSent = { created -> sent = true; scope.launch { sheet.hide() }.invokeOnCompletion { onSent(created) } },
                onFailed = { failure = it ?: "Couldn't send your feedback. Please try again." },
            )
        }
    }
    AppSheet({ if (!server.sending && !sent) onDismiss() }, "feedback.new_sheet", sheet) {
        // Full height, so the sheet never resizes under the keyboard (see SemesterSheet).
        Column(Modifier.fillMaxWidth().fillMaxHeight().imePadding()) {
            Text("New feedback", Modifier.padding(horizontal = Space.xl).semantics { heading() }, style = MaterialTheme.typography.headlineSmallEmphasized)
            Column(
                Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = Space.xl, vertical = Space.lg),
                verticalArrangement = Arrangement.spacedBy(Space.md),
            ) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                    FeedbackCategory.entries.forEach { category ->
                        ChoiceChip(
                            category == draft.category,
                            { onDraft(draft.copy(category = category)) },
                            category.label,
                            Modifier.testTag("feedback.category.${category.name.lowercase()}"),
                            icon = category.icon,
                            enabled = !server.sending,
                        )
                    }
                }
                DraftField(
                    draft.title, { onDraft(draft.copy(title = it)) }, "Title", draft.category.titleHint, TITLE_MAX, "feedback.title",
                    error = "Add a title".takeIf { tried && draft.title.isBlank() },
                    enabled = !server.sending,
                    lines = TextFieldLineLimits.SingleLine,
                )
                DraftField(
                    draft.body, { onDraft(draft.copy(body = it)) }, "Details", draft.category.detailsHint, BODY_MAX, "feedback.details",
                    error = "Add a few details".takeIf { tried && draft.body.isBlank() },
                    enabled = !server.sending,
                    lines = TextFieldLineLimits.MultiLine(5, 12),
                )
                LogsChoice(draft.includeLogs, { onDraft(draft.copy(includeLogs = it)) }, diagnostics, enabled = !server.sending)
            }
            Column(Modifier.padding(start = Space.xl, end = Space.xl, bottom = Space.lg), verticalArrangement = Arrangement.spacedBy(Space.sm)) {
                failure?.let { Callout(Lucide.TriangleAlert, AppTheme.tones.danger, it, Modifier.testTag("feedback.failure")) }
                // The route is read in a moment; wait briefly so app/device info is complete.
                val waiting = server.sending || sent || route.isEmpty()
                Button(submit.takeUnless { waiting }, Modifier.fillMaxWidth().testTag("feedback.submit")) {
                    if (server.sending) LoadingIndicator(Modifier.size(24.dp)) else Text("Send feedback")
                }
            }
        }
    }
}

@Composable
private fun DraftField(
    value: String,
    onValue: (String) -> Unit,
    label: String,
    hint: String,
    max: Int,
    tag: String,
    error: String?,
    enabled: Boolean,
    lines: TextFieldLineLimits,
) {
    // Only near the limit, where it matters.
    val counter = "${value.length}/$max".takeIf { value.length >= max * 4 / 5 }
    OutlinedTextField(
        rememberSyncedTextFieldState(value, onValue),
        Modifier.fillMaxWidth().testTag(tag),
        enabled = enabled,
        label = { Text(label) },
        placeholder = { Text(hint) },
        supportingText = (error ?: counter)?.let { { Text(it) } },
        isError = error != null,
        inputTransformation = InputTransformation.maxLengthReject(max),
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.Sentences,
            imeAction = if (lines == TextFieldLineLimits.SingleLine) ImeAction.Next else ImeAction.Default,
        ),
        lineLimits = lines,
        shape = AppTheme.shapes.large,
    )
}

@Composable
private fun LogsChoice(on: Boolean, onChange: (Boolean) -> Unit, diagnostics: FeedbackDiagnostics, enabled: Boolean) {
    val haptics = rememberHaptics()
    val scheme = MaterialTheme.colorScheme
    val summary = listOf(
        diagnostics.appVersion.takeIf { it.isNotBlank() }?.let { v ->
            if (diagnostics.buildCode > 0) "App $v (${diagnostics.buildCode})" else "App $v"
        },
        diagnostics.route.takeIf { it.isNotBlank() },
        diagnostics.osVersion.takeIf { it.isNotBlank() } ?: diagnostics.platform.takeIf { it.isNotBlank() },
    ).filterNotNull().joinToString(" · ")
    Column(Modifier.fillMaxWidth().clip(AppTheme.shapes.large).background(scheme.surfaceContainerHigh)) {
        Row(
            Modifier.fillMaxWidth()
                .toggleable(on, enabled = enabled, role = Role.Switch) { haptics.toggle(it); onChange(it) }
                .testTag("feedback.include_logs").heightIn(min = 56.dp).padding(horizontal = Space.lg, vertical = Space.md),
            horizontalArrangement = Arrangement.spacedBy(Space.md),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Attach app logs", style = MaterialTheme.typography.titleSmall, color = scheme.onSurface)
                Text(
                    "Recent activity logs to help debug issues.",
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                )
            }
            AppSwitch(on, null, enabled = enabled)
        }
        HorizontalDivider(Modifier.padding(horizontal = Space.lg), color = scheme.outlineVariant.copy(alpha = 0.5f))
        Column(Modifier.fillMaxWidth().padding(horizontal = Space.lg, vertical = Space.md), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
            if (summary.isNotBlank()) {
                Text("Sent automatically: $summary", style = MaterialTheme.typography.labelMedium.nums(), color = scheme.onSurfaceVariant)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                val safe = AppTheme.tones.success
                Icon(Lucide.ShieldCheck, null, Modifier.size(14.dp), tint = safe.base)
                Text("No passwords, cookies, or OTPs.", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
            }
        }
    }
}

private val FeedbackCategory.titleHint: String
    get() = when (this) {
        FeedbackCategory.BUG -> "What went wrong?"
        FeedbackCategory.FEATURE -> "What should the app do?"
        FeedbackCategory.VTOP -> "Which page isn't working?"
        FeedbackCategory.OTHER -> "What is it about?"
    }

private val FeedbackCategory.detailsHint: String
    get() = when (this) {
        FeedbackCategory.BUG -> "What were you doing, and what did you see?"
        FeedbackCategory.FEATURE -> "How would it help you?"
        FeedbackCategory.VTOP -> "When did it stop, and what does the app show?"
        FeedbackCategory.OTHER -> "Tell us more"
    }
