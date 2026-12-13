package vitapmate.features.developer

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.CloudDownload
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.SquareActivity
import vitapmate.core.Run
import vitapmate.core.RunKind
import vitapmate.data.OtpPrompt
import vitapmate.data.epochDayOf
import vitapmate.observability.Inspector
import vitapmate.platform.nowMs
import vitapmate.ui.ACTIVITY
import vitapmate.ui.AppSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.ChoiceChip
import vitapmate.ui.EmptyState
import vitapmate.ui.GroupItem
import vitapmate.ui.LocalNav
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.formatDay
import vitapmate.ui.nums

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ActivitySheet(
    onDismiss: () -> Unit,
    onRefreshAll: (() -> Unit)? = null,
    refreshRunning: Boolean = false,
    refreshStatus: String? = null,
) {
    // Opens once the runs are read, straight at its height (wrapping them, at most 4/5 of the
    // screen): no half-height stop, no jump when they arrive.
    val runs = Inspector.recentRuns.collectAsState().value ?: return
    val nav = LocalNav.current
    val density = LocalDensity.current
    val containerHeightPx = LocalWindowInfo.current.containerSize.height
    val max = if (containerHeightPx > 0) with(density) { (containerHeightPx * 0.8f).toDp() } else 600.dp
    val live = liveOf(runs)
    AppSheet(onDismiss, "activity.sheet") {
        Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Activity", Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
            Button({ onDismiss(); nav.push(Route.Screen(ACTIVITY)) }, Modifier.testTag("activity.all"), variant = ButtonVariant.Ghost) { Text("See all") }
        }
        val card = MaterialTheme.colorScheme.surfaceContainerHigh
        LazyColumn(Modifier.heightIn(max = max), contentPadding = PaddingValues(8.dp, 0.dp, 8.dp, 16.dp), verticalArrangement = Arrangement.spacedBy(RUN_GAP)) {
            if (onRefreshAll != null) {
                item(key = "refresh_all", contentType = "refresh") {
                    Box(Modifier.padding(bottom = 6.dp).clip(MaterialTheme.shapes.extraLarge)) {
                        GroupItem(
                            "Refresh all",
                            "activity.refresh_all",
                            Lucide.CloudDownload,
                            refreshStatus ?: "Update all your VTOP pages now",
                            onClick = onRefreshAll,
                            trailing = { if (refreshRunning) LoadingIndicator(Modifier.size(30.dp)) },
                            on = refreshRunning,
                            highlight = true,
                            below = { if (refreshRunning) LinearWavyProgressIndicator(Modifier.fillMaxWidth().padding(top = 8.dp)) },
                        )
                    }
                }
            }
            live?.let { run ->
                item(key = "live", contentType = "live") {
                    // The prompt opens over the app, so the sheet steps aside for it.
                    LiveRunHero(run, { onDismiss(); OtpPrompt.reopen() }, Modifier.then(quickItem()).padding(bottom = 8.dp))
                }
            }
            runItems(runs.filter { it !== live }, SHEET_RUNS, card, empty = if (live == null) "Nothing yet" else null)
        }
    }
}

@Composable
fun ActivityScreen(showOlder: Boolean = false) {
    var older by remember { mutableStateOf(showOlder) }
    var filter by rememberSaveable { mutableStateOf(RunFilter.ALL) }
    val unfolded = remember { mutableStateListOf<String>() }
    val runs = rememberAllRuns(older)
    val live = runs?.let(::liveOf)
    val rest = runs?.filter { it !== live }
    val card = AppTheme.colors.card
    Page("Activity", ACTIVITY) { padding ->
        LazyColumn(
            contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding()),
            verticalArrangement = Arrangement.spacedBy(RUN_GAP),
        ) {
            live?.let { run ->
                item(key = "live", contentType = "live") { LiveRunHero(run, OtpPrompt::reopen, Modifier.then(quickItem()).padding(top = 4.dp, bottom = 6.dp)) }
            }
            if (!rest.isNullOrEmpty()) {
                item(key = "filters", contentType = "filters") { Filters(rest, filter, { filter = it }, Modifier.then(quickItem())) }
            }
            runItems(
                rest?.filter(filter.test),
                Int.MAX_VALUE,
                card,
                empty = when {
                    filter != RunFilter.ALL -> "Nothing here"
                    live == null -> "Nothing yet"
                    else -> null
                },
                unfolded = unfolded,
            )
            if (!older && runs != null) {
                item(key = "older") {
                    Box(Modifier.fillMaxWidth().then(quickItem()).padding(vertical = 13.dp), Alignment.Center) {
                        Button({ older = true }, Modifier.testTag("activity.older"), variant = ButtonVariant.Tonal) { Text("Show older") }
                    }
                }
            }
        }
    }
}

@Composable
internal fun rememberAllRuns(older: Boolean): List<Run>? {
    val recent by Inspector.recentRuns.collectAsState()
    if (!older) return recent
    // This session's runs stay while both files are read.
    return Inspector.allRuns.collectAsState().value ?: recent
}

/** The run pinned on top: the newest still going, or waiting for the OTP. */
private fun liveOf(runs: List<Run>): Run? = runs.firstOrNull { it.running || it.waiting }

private const val SHEET_RUNS = 5

internal val RUN_GAP = 3.dp

/** Activity's chips: each a view over what Rust says of a run. */
private enum class RunFilter(val label: String, val test: (Run) -> Boolean) {
    ALL("All", { true }),
    LOOK("Needs a look", { it.failed || it.waiting }),
    YOURS("Yours", { it.kind == RunKind.USER }),
    BACKGROUND("Background", { it.kind == RunKind.BACKGROUND }),
}

@Composable
private fun Filters(runs: List<Run>, picked: RunFilter, onPick: (RunFilter) -> Unit, modifier: Modifier) {
    Row(modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp, vertical = 2.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        RunFilter.entries.forEach { f ->
            val on = f == picked
            ChoiceChip(
                selected = on,
                onClick = { onPick(f) },
                label = "${f.label}  ${runs.count(f.test)}",
                modifier = Modifier.testTag("activity.filter.${f.name.lowercase()}"),
                icon = if (on) Lucide.Check else null,
            )
        }
    }
}

/** A run's place in the list: its card, or back-to-back quiet runs folded into one row. */
private sealed interface Entry {
    data class Card(val run: Run) : Entry
    data class Fold(val id: String, val runs: List<Run>, val open: Boolean) : Entry
}

/**
 * [runs] grouped by when they ended, newest first, each group one segmented card stack. With
 * [unfolded] (the fold ids opened), 2+ quiet runs in a row fold into one row that opens in place.
 * [empty] shows when nothing is left; null shows nothing.
 */
internal fun LazyListScope.runItems(
    runs: List<Run>?,
    limit: Int,
    container: Color,
    inset: Dp = 0.dp,
    empty: String? = "Nothing yet",
    unfolded: SnapshotStateList<String>? = null,
) {
    if (runs == null) return
    if (runs.isEmpty()) {
        empty?.let { item(key = "empty", contentType = "empty") { EmptyState(Lucide.SquareActivity, it, Modifier.fillMaxWidth().then(quickItem()).padding(vertical = 32.dp)) } }
        return
    }
    val now = nowMs()
    val shown = runs.filter { it.running } + runs.filterNot { it.running }.take(limit)
    shown.groupBy { groupOf(it, now) }.entries.forEachIndexed { gi, (g, members) ->
        item(key = "group.$g", contentType = "group") { GroupHeader(g, members, gi == 0, inset) }
        val entries = entriesOf(members, unfolded)
        entries.forEachIndexed { i, entry ->
            when (entry) {
                is Entry.Card -> item(key = entry.run.id, contentType = "run") {
                    RunCard(entry.run, container, flowSegment(i, entries.lastIndex), Modifier.then(quickItem()).padding(horizontal = inset))
                }
                is Entry.Fold -> item(key = entry.id, contentType = "fold") {
                    QuietFold(entry, container, flowSegment(i, entries.lastIndex), Modifier.then(quickItem()).padding(horizontal = inset)) {
                        unfolded?.let { if (!it.remove(entry.id)) it.add(entry.id) }
                    }
                }
            }
        }
    }
}

private fun entriesOf(members: List<Run>, unfolded: SnapshotStateList<String>?): List<Entry> {
    if (unfolded == null) return members.map(Entry::Card)
    val streaks = mutableListOf<MutableList<Run>>()
    for (run in members) {
        val last = streaks.lastOrNull()
        if (run.quiet && last != null && last.first().quiet) last += run else streaks += mutableListOf(run)
    }
    return streaks.flatMap { streak ->
        if (streak.size < 2) streak.map(Entry::Card)
        else {
            val id = "fold.${streak.first().id}"
            val open = id in unfolded
            listOf(Entry.Fold(id, streak, open)) + if (open) streak.map(Entry::Card) else emptyList()
        }
    }
}

@Composable
private fun LazyItemScope.GroupHeader(group: String, members: List<Run>, first: Boolean, inset: Dp) {
    val scheme = MaterialTheme.colorScheme
    val danger = AppTheme.tones.danger.base
    val failed = members.count { it.failed && !it.running }
    Text(
        buildAnnotatedString {
            append(group)
            if (group != NOW) withStyle(SpanStyle(color = scheme.onSurfaceVariant, fontWeight = FontWeight.Medium)) {
                append("  ${members.size}")
                if (failed > 0) {
                    append(" · ")
                    withStyle(SpanStyle(color = danger, fontWeight = FontWeight.SemiBold)) { append("$failed failed") }
                }
            }
        },
        Modifier.then(quickItem()).padding(start = inset + 10.dp, top = if (first) 6.dp else 14.dp, bottom = 6.dp),
        style = MaterialTheme.typography.titleSmall.nums(),
        color = scheme.onSurface,
    )
}

@Composable
private fun QuietFold(fold: Entry.Fold, container: Color, shape: Shape, modifier: Modifier, onToggle: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val turn by animateFloatAsState(if (fold.open) 180f else 0f, MaterialTheme.motionScheme.fastSpatialSpec(), label = "fold-chevron")
    Surface(onToggle, modifier.fillMaxWidth().testTag("activity.fold"), shape = shape, color = container) {
        Row(Modifier.padding(start = 12.dp, end = 14.dp, top = 10.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.width(38.dp), Alignment.Center) {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    repeat(2) { Box(Modifier.size(7.dp).border(1.5.dp, scheme.outline, CircleShape)) }
                }
            }
            Text(
                buildAnnotatedString {
                    withStyle(SpanStyle(color = scheme.onSurface.copy(alpha = 0.8f), fontWeight = FontWeight.Medium)) { append("${fold.runs.size} quiet runs") }
                    append(" · " + fold.runs.map { it.title }.distinct().joinToString(", "))
                },
                Modifier.weight(1f),
                style = MaterialTheme.typography.bodyMedium.nums(),
                color = scheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Icon(Lucide.ChevronDown, if (fold.open) "Fold" else "Unfold", Modifier.size(16.dp).rotate(turn), tint = scheme.onSurfaceVariant)
        }
    }
}

private const val NOW = "Now"

private fun groupOf(run: Run, now: Long): String {
    if (run.running || run.waiting) return NOW
    // A time ahead of the clock (it was set back since) counts as now.
    val end = minOf(run.endT ?: run.startT, now)
    val day = epochDayOf(end)
    return when (epochDayOf(now) - day) {
        0 -> if (now - end < 15 * 60_000) "Just now" else "Earlier today"
        1 -> "Yesterday"
        in 2..6 -> formatDay(day, "EEEE")
        else -> formatDay(day, "EEE d MMM")
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun LazyItemScope.quickItem(): Modifier = MaterialTheme.motionScheme.let {
    Modifier.animateItem(fadeInSpec = it.fastEffectsSpec(), placementSpec = it.fastSpatialSpec(), fadeOutSpec = it.fastEffectsSpec())
}
