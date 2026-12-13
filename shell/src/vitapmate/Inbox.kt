package vitapmate

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Bell
import com.composables.icons.lucide.BookOpenCheck
import com.composables.icons.lucide.CalendarCheck
import com.composables.icons.lucide.CalendarClock
import com.composables.icons.lucide.CalendarDays
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.ClipboardList
import com.composables.icons.lucide.DoorOpen
import com.composables.icons.lucide.EllipsisVertical
import com.composables.icons.lucide.FileText
import com.composables.icons.lucide.GraduationCap
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import kotlinx.coroutines.launch
import vitapmate.core.Change
import vitapmate.core.ChangeDelta
import vitapmate.core.ChangeKind
import vitapmate.core.ChangeTone
import vitapmate.core.ChangesAction
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.LocalPageVisible
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.data.epochDayOf
import vitapmate.data.minuteOf
import vitapmate.data.offMain
import vitapmate.data.orNull
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.observability.logAction
import vitapmate.platform.nowMs
import vitapmate.ui.AppDialog
import vitapmate.ui.AppTheme
import vitapmate.ui.Chevron
import vitapmate.ui.Dot
import vitapmate.ui.EmptyView
import vitapmate.ui.GroupItem
import vitapmate.ui.INBOX
import vitapmate.ui.LocalNav
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.ScrollToTopOnReselect
import vitapmate.ui.StatusChip
import vitapmate.ui.Tone
import vitapmate.ui.clock
import vitapmate.ui.formatDay
import vitapmate.ui.heroCookie
import vitapmate.ui.is24Hour
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.rememberHaptics
import vitapmate.ui.tappable

/**
 * A screen to open from outside (a change notification, a launcher shortcut); the shell opens it
 * and clears it. One per activity: a launcher shortcut clears the task, and the activity on its way
 * out must not take the new one's request.
 */
class OpenRequest {
    var screen by mutableStateOf<String?>(null)
}

val LocalOpenRequest = staticCompositionLocalOf { OpenRequest() }

suspend fun pageOpened(page: String) {
    val kind = ChangeKind.entries.firstOrNull { pageOf(it) == page } ?: return
    orNull { coreFlow("inbox.page_seen") { c, id -> c.changesAction(id, ChangesAction.MarkPageSeen(kind)) } }
}

@Composable
fun rememberUnseenChanges(): Int = AppStore.view.unseenChanges.toInt()

@Composable
fun InboxRow(count: Int) {
    val nav = LocalNav.current
    val tabs = rememberNavTabs()
    GroupItem(
        "Changes",
        "more.inbox",
        Lucide.Bell,
        if (count > 0) "$count new since you last checked" else "What changed on VTOP",
        onClick = { if (INBOX in tabs) nav.goTab(INBOX) else nav.push(Route.Screen(INBOX)) },
        highlight = count > 0,
        trailing = {
            if (count > 0) {
                Box(Modifier.size(24.dp).background(MaterialTheme.colorScheme.error, CircleShape), Alignment.Center) {
                    Text(if (count > 9) "9+" else "$count", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onError)
                }
            } else {
                Chevron()
            }
        },
    )
}

/** Which changes the list shows: all, the urgent ones, or one kind. */
private sealed interface InboxFilter {
    data object All : InboxFilter
    data object Urgent : InboxFilter
    data class Of(val kind: ChangeKind) : InboxFilter
}

private fun InboxFilter.keeps(change: Change): Boolean = when (this) {
    InboxFilter.All -> true
    InboxFilter.Urgent -> change.urgent
    is InboxFilter.Of -> change.kind == kind
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun InboxScreen() {
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    var changes by remember { mutableStateOf<List<Change>?>(null) }
    var fresh by remember { mutableStateOf(emptySet<String>()) }
    var filter by remember { mutableStateOf<InboxFilter>(InboxFilter.All) }
    var menu by remember { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    val visible = LocalPageVisible.current
    val unseenCount by rememberUpdatedState(AppStore.view.unseenChanges)
    // Only mark seen while actually on screen (pre-warmed tabs in HorizontalPager stay unseen),
    // and reload on each visit or if new changes arrive while viewing.
    LaunchedEffect(visible) {
        if (!visible) return@LaunchedEffect
        var firstInVisit = true
        snapshotFlow { unseenCount }.collect { count ->
            if (!firstInVisit && count == 0u) return@collect
            val keepFresh = !firstInVisit
            firstInVisit = false
            flow("inbox.open") { id ->
                val (unseen, all) = offMain("ui.inbox", "open", id) {
                    val core = AppCore.await()
                    (core.unseenChangeIds(id).toSet() to core.changes(id)).also { core.changesAction(id, ChangesAction.MarkAllSeen) }
                } ?: (emptySet<String>() to emptyList())
                fresh = if (keepFresh) fresh + unseen else unseen
                changes = all
                Log.info("ui.inbox", "open", id, mapOf("changes" to "${changes?.size}", "new" to "${fresh.size}"))
            }
        }
    }
    val open: (Change) -> Unit = { change ->
        scope.logAction("inbox.open_change", "ui.inbox", "open ${change.kind.name.lowercase()}")
        val target = pageOf(change.kind)
        if (target in navTabs) nav.goTab(target) else nav.push(Route.Screen(target))
    }
    Page("Changes", INBOX, actions = {
        if (!changes.isNullOrEmpty()) {
            Box {
                IconButton({ menu = true }, Modifier.testTag("inbox.more")) { Icon(Lucide.EllipsisVertical, "More") }
                DropdownMenu(menu, { menu = false }) {
                    DropdownMenuItem(
                        { Text("Clear all…", color = MaterialTheme.colorScheme.error) },
                        { menu = false; confirmClear = true },
                        Modifier.testTag("inbox.clear"),
                        leadingIcon = { Icon(Lucide.Trash2, null, tint = MaterialTheme.colorScheme.error) },
                    )
                }
            }
        }
    }) { padding ->
        val list = changes ?: return@Page
        if (list.isEmpty()) {
            Box(Modifier.fillMaxSize().padding(padding), Alignment.Center) { EmptyView(Lucide.Bell, "No changes yet", Modifier.testTag("inbox.empty")) }
            return@Page
        }
        val newIds = fresh
        val urgent = remember(list) { list.filter { it.urgent } }
        // A filter whose changes are gone (none left of that kind) falls back to all.
        val shownFilter = filter.takeIf { f -> f == InboxFilter.All || list.any { f.keeps(it) } } ?: InboxFilter.All
        val shown = remember(list, shownFilter) { list.filter { shownFilter.keeps(it) } }
        val today = epochDayOf(nowMs())
        val listState = rememberLazyListState()
        ScrollToTopOnReselect(listState)
        LazyColumn(
            state = listState,
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 16.dp),
            verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap),
        ) {
            item("summary") { InboxSummary(newIds.size, list.size) }
            if (shownFilter == InboxFilter.All && urgent.isNotEmpty()) {
                item("spotlight") { Spotlight(urgent, Modifier.padding(top = 12.dp), open) }
            }
            item("filters") { InboxFilters(list, urgent.size, shownFilter) { filter = it } }
            shown.groupBy { epochDayOf(it.atMs) }.forEach { (day, items) ->
                item("day.$day") { DayHeader(dayLabel(day, today), items.count { it.id in newIds }, items.size) }
                itemsIndexed(items, key = { _, c -> c.id }) { i, change ->
                    ChangeRow(change, change.id in newIds, ListItemDefaults.segmentedShapes(i, items.size).shape) { open(change) }
                }
            }
        }
    }
    val list = changes.orEmpty()
    if (confirmClear && list.isNotEmpty()) {
        ClearDialog(
            total = list.size,
            urgent = list.count { it.urgent },
            new = list.count { it.id in fresh },
            onDismiss = { confirmClear = false },
        ) {
            confirmClear = false
            scope.launch {
                if (attempt { coreFlow("inbox.clear") { c, f -> c.changesAction(f, ChangesAction.Clear) } }.isSuccess) {
                    changes = emptyList()
                    filter = InboxFilter.All
                }
            }
        }
    }
}

private fun dayLabel(day: Int, today: Int): String = when (today - day) {
    0 -> "Today"
    1 -> "Yesterday"
    else -> formatDay(day, "EEEE, d MMMM")
}

/** "5 new · 14 total" under the title, or "14 total · all caught up". */
@Composable
private fun InboxSummary(new: Int, total: Int) {
    val scheme = MaterialTheme.colorScheme
    Row(Modifier.padding(start = 4.dp, top = 2.dp).testTag("inbox.summary"), verticalAlignment = Alignment.CenterVertically) {
        if (new > 0) Dot(Modifier.padding(end = 8.dp), size = 8.dp, color = AppTheme.tones.accent)
        Text(
            if (new == 0) "$total total · all caught up" else "$new new · $total total",
            style = MaterialTheme.typography.bodyMedium.nums(),
            color = scheme.onSurfaceVariant,
        )
    }
}

/** The urgent changes first, the newest one large with a button to its page. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Spotlight(urgent: List<Change>, modifier: Modifier = Modifier, open: (Change) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val danger = AppTheme.tones.danger
    val lead = urgent.first()
    Column(
        modifier.fillMaxWidth()
            .clip(MaterialTheme.shapes.extraLarge)
            .background(danger.subtle)
            .heroCookie()
            .padding(start = 16.dp, top = 16.dp, end = 16.dp, bottom = 12.dp)
            .testTag("inbox.spotlight"),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(Lucide.TriangleAlert, null, Modifier.size(14.dp), tint = danger.base)
            Text(
                "Needs a look · ${urgent.size}",
                Modifier.padding(start = 6.dp),
                style = MaterialTheme.typography.labelLarge.nums(),
                color = danger.base,
            )
        }
        Row(Modifier.padding(top = 12.dp), verticalAlignment = Alignment.Top) {
            KindBadge(lead.kind, danger, 48.dp)
            Column(Modifier.weight(1f).padding(start = 12.dp)) {
                Text(lead.title, style = MaterialTheme.typography.titleMedium, color = danger.onSubtle)
                Text(lead.body, Modifier.padding(top = 2.dp), style = MaterialTheme.typography.bodyMedium, color = danger.onSubtle.copy(alpha = 0.85f))
                lead.delta?.let { DeltaPill(it, Modifier.padding(top = 10.dp).testTag("inbox.spotlight.delta"), large = true) }
            }
        }
        Button(
            { open(lead) },
            Modifier.padding(top = 14.dp).testTag("inbox.spotlight.open"),
            colors = ButtonDefaults.buttonColors(scheme.error, scheme.onError),
        ) {
            Icon(iconOf(lead.kind), null, Modifier.size(ButtonDefaults.IconSize))
            Text("Open ${pageNameOf(lead.kind)}", Modifier.padding(start = ButtonDefaults.IconSpacing))
        }
        urgent.drop(1).forEach { change ->
            HorizontalDivider(Modifier.padding(top = 12.dp), color = danger.base.copy(alpha = 0.22f))
            Row(
                Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium).tappable({ open(change) }, change.title).padding(vertical = 10.dp).testTag("inbox.spotlight.item"),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                KindBadge(change.kind, danger, 32.dp)
                Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
                    Text(change.title, style = MaterialTheme.typography.titleSmall, color = danger.onSubtle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(change.body, style = MaterialTheme.typography.bodySmall, color = danger.onSubtle.copy(alpha = 0.8f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Chevron()
            }
        }
    }
}

/** All, Urgent, then each kind that has changes, with counts. */
@Composable
private fun InboxFilters(list: List<Change>, urgent: Int, picked: InboxFilter, onPick: (InboxFilter) -> Unit) {
    val haptics = rememberHaptics()
    val kinds = remember(list) { list.groupingBy { it.kind }.eachCount() }
    val chips = buildList {
        add(Triple<InboxFilter, String, Int>(InboxFilter.All, "All", list.size))
        if (urgent > 0) add(Triple(InboxFilter.Urgent, "Urgent", urgent))
        ChangeKind.entries.forEach { kind -> kinds[kind]?.let { add(Triple(InboxFilter.Of(kind), labelOf(kind), it)) } }
    }
    LazyRow(
        Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 4.dp).testTag("inbox.filters"),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(chips, key = { it.second }) { (filter, label, count) ->
            val selected = filter == picked
            val danger = filter == InboxFilter.Urgent
            val tag = when (filter) {
                InboxFilter.All -> "all"
                InboxFilter.Urgent -> "urgent"
                is InboxFilter.Of -> filter.kind.name.lowercase()
            }
            FilterChip(
                selected = selected,
                onClick = { haptics.tick(); onPick(filter) },
                label = {
                    Text(
                        buildAnnotatedString {
                            append(label)
                            withStyle(SpanStyle(fontWeight = FontWeight.Normal)) { append("  $count") }
                        },
                        style = MaterialTheme.typography.labelLarge.nums(),
                        maxLines = 1,
                    )
                },
                leadingIcon = if (selected) ({ Icon(Lucide.Check, null, Modifier.size(FilterChipDefaults.IconSize)) }) else null,
                colors = if (danger) {
                    val tone = AppTheme.tones.danger
                    FilterChipDefaults.filterChipColors(
                        labelColor = tone.base,
                        selectedContainerColor = tone.subtle,
                        selectedLabelColor = tone.onSubtle,
                        selectedLeadingIconColor = tone.onSubtle,
                    )
                } else FilterChipDefaults.filterChipColors(),
                modifier = Modifier.testTag("inbox.filter.$tag"),
            )
        }
    }
}

/** A quiet day header with its new count (or its count) on the right. */
@Composable
private fun DayHeader(day: String, new: Int, total: Int) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = 16.dp, bottom = 6.dp).testTag("inbox.day"),
        verticalAlignment = Alignment.Bottom,
    ) {
        Text(day, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall, color = scheme.onSurfaceVariant)
        Text(
            if (new > 0) "$new new" else "$total",
            style = MaterialTheme.typography.labelMedium.nums(),
            color = if (new > 0) AppTheme.tones.accent else scheme.onSurfaceVariant,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ChangeRow(change: Change, new: Boolean, shape: Shape, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val accent = tones.accent
    val badge = when {
        change.urgent -> tones.danger
        new -> tones.accentTone
        else -> Tone(scheme.onSurfaceVariant, scheme.surfaceContainerHighest, scheme.onSurfaceVariant)
    }
    Row(
        Modifier.fillMaxWidth()
            .clip(shape)
            .background(if (new) tones.accentTone.subtle.copy(alpha = 0.6f) else AppTheme.colors.card)
            .then(
                // The accent edge marks what came since the last visit, for the whole visit.
                if (new) Modifier.drawBehind {
                    val w = 3.dp.toPx()
                    drawRoundRect(accent, Offset(0f, 10.dp.toPx()), Size(w, size.height - 20.dp.toPx()), CornerRadius(w, w))
                } else Modifier,
            )
            .tappable(onClick, change.title)
            .padding(start = 12.dp, top = 12.dp, end = 14.dp, bottom = 12.dp)
            .testTag("inbox.change"),
        verticalAlignment = Alignment.Top,
    ) {
        KindBadge(change.kind, badge, 40.dp)
        Column(Modifier.weight(1f).padding(start = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(change.title, Modifier.weight(1f).padding(end = 8.dp), style = MaterialTheme.typography.titleSmall)
                Text(clock(minuteOf(change.atMs), is24Hour()), style = MaterialTheme.typography.labelSmall.nums(), color = scheme.onSurfaceVariant)
            }
            Text(change.body, Modifier.padding(top = 2.dp), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
            val delta = change.delta
            if (delta != null || new) {
                FlowRow(
                    Modifier.padding(top = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                    itemVerticalAlignment = Alignment.CenterVertically,
                ) {
                    if (delta != null) {
                        DeltaPill(delta)
                        delta.label?.let { StatusChip(it, if (delta.tone == ChangeTone.DANGER) tones.danger else neutralTone, Modifier.testTag("inbox.change.label")) }
                    }
                    if (new) StatusChip("New", tones.accentTone, Modifier.testTag("inbox.change.new"))
                }
            }
        }
    }
}

/** "78% → 73%" in the delta's tone; just the new value when there was none before. */
@Composable
private fun DeltaPill(delta: ChangeDelta, modifier: Modifier = Modifier, large: Boolean = false) {
    val tone = toneOf(delta.tone)
    val bg = if (large) tone.base else tone.subtle
    val fg = if (large) MaterialTheme.colorScheme.surface else tone.onSubtle
    Text(
        buildAnnotatedString {
            delta.before?.let { before ->
                withStyle(SpanStyle(color = fg.copy(alpha = 0.7f), fontWeight = FontWeight.Medium)) { append(before) }
                append(" → ")
            }
            append(delta.after)
        },
        modifier.background(bg, RoundedCornerShape(50)).padding(horizontal = if (large) 12.dp else 9.dp, vertical = if (large) 5.dp else 3.dp).testTag("inbox.delta"),
        style = (if (large) MaterialTheme.typography.titleSmall else MaterialTheme.typography.labelMedium).nums(fontWeight = FontWeight.Bold),
        color = fg,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun KindBadge(kind: ChangeKind, tone: Tone, size: Dp) {
    Box(Modifier.size(size).background(tone.subtle, shapeOf(kind)), Alignment.Center) {
        Icon(iconOf(kind), null, Modifier.size(size * 0.45f), tint = tone.base)
    }
}

@Composable
private fun ClearDialog(total: Int, urgent: Int, new: Int, onDismiss: () -> Unit, onConfirm: () -> Unit) {
    val tones = AppTheme.tones
    AppDialog(
        onDismiss = onDismiss,
        title = if (total == 1) "Clear this change?" else "Clear all $total changes?",
        confirm = "Clear all",
        onConfirm = onConfirm,
        modifier = Modifier.testTag("inbox.clear.dialog"),
        icon = Lucide.Trash2,
        danger = true,
        confirmTag = "inbox.clear.confirm",
        dismissTag = "inbox.clear.cancel",
    ) {
        FlowRow(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (urgent > 0) StatusChip("$urgent urgent", tones.danger)
            if (new > 0) StatusChip("$new new", tones.accentTone)
            StatusChip("$total in all", neutralTone)
        }
        Text(
            "They leave this list for good. Your pages stay as they are, and new changes still show up here.",
            Modifier.padding(top = 12.dp),
        )
    }
}

@Composable
private fun toneOf(tone: ChangeTone): Tone = when (tone) {
    ChangeTone.NEUTRAL -> neutralTone
    ChangeTone.POSITIVE -> AppTheme.tones.success
    ChangeTone.WARNING -> AppTheme.tones.warning
    ChangeTone.DANGER -> AppTheme.tones.danger
}

private fun labelOf(kind: ChangeKind): String = when (kind) {
    ChangeKind.ATTENDANCE -> "Attendance"
    ChangeKind.MARKS -> "Marks"
    ChangeKind.TIMETABLE -> "Timetable"
    ChangeKind.EXAMS -> "Exams"
    ChangeKind.GRADES -> "Grades"
    ChangeKind.OUTING -> "Outing"
    ChangeKind.FILES -> "Files"
    ChangeKind.CALENDAR -> "Calendar"
}

private fun pageNameOf(kind: ChangeKind): String = when (kind) {
    ChangeKind.FILES -> "course page"
    else -> labelOf(kind).lowercase()
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun shapeOf(kind: ChangeKind): Shape = when (kind) {
    ChangeKind.ATTENDANCE -> MaterialShapes.Cookie9Sided.toShape()
    ChangeKind.MARKS -> MaterialShapes.Sunny.toShape()
    ChangeKind.TIMETABLE -> MaterialShapes.Clover4Leaf.toShape()
    ChangeKind.EXAMS -> MaterialShapes.Cookie7Sided.toShape()
    ChangeKind.GRADES -> MaterialShapes.SoftBurst.toShape()
    ChangeKind.OUTING -> MaterialShapes.Pentagon.toShape()
    ChangeKind.FILES -> MaterialShapes.Gem.toShape()
    ChangeKind.CALENDAR -> MaterialShapes.Flower.toShape()
}

private fun iconOf(kind: ChangeKind): ImageVector = when (kind) {
    ChangeKind.ATTENDANCE -> Lucide.CalendarCheck
    ChangeKind.MARKS -> Lucide.ClipboardList
    ChangeKind.TIMETABLE -> Lucide.CalendarClock
    ChangeKind.EXAMS -> Lucide.BookOpenCheck
    ChangeKind.GRADES -> Lucide.GraduationCap
    ChangeKind.OUTING -> Lucide.DoorOpen
    ChangeKind.FILES -> Lucide.FileText
    ChangeKind.CALENDAR -> Lucide.CalendarDays
}

fun pageOf(kind: ChangeKind): String = when (kind) {
    ChangeKind.ATTENDANCE -> "attendance"
    ChangeKind.MARKS -> "marks"
    ChangeKind.TIMETABLE -> "timetable"
    ChangeKind.EXAMS -> "exams"
    ChangeKind.GRADES -> "grades"
    ChangeKind.OUTING -> "outing"
    ChangeKind.FILES -> "coursepage"
    ChangeKind.CALENDAR -> "calendar"
}
