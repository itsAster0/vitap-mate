package vitapmate.features.developer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Search
import com.composables.icons.lucide.Share2
import com.composables.icons.lucide.Split
import com.composables.icons.lucide.SquareActivity
import kotlinx.coroutines.launch
import kotlin.math.log10
import vitapmate.core.DataSource
import vitapmate.core.FlowFilter
import vitapmate.core.FlowList
import vitapmate.core.FlowState
import vitapmate.core.FlowSummary
import vitapmate.core.LogLevel
import vitapmate.data.epochDayOf
import vitapmate.observability.Inspector
import vitapmate.ui.AppTheme
import vitapmate.ui.EmptyView
import vitapmate.ui.INSPECTOR
import vitapmate.ui.IconAction
import vitapmate.ui.LocalNav
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.durationText
import vitapmate.ui.formatDay
import vitapmate.ui.nums
import vitapmate.ui.rememberNow
import vitapmate.ui.system.IconActionKind

@Composable
fun InspectorScreen() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var min by rememberSaveable { mutableStateOf(LogLevel.TRACE) }
    var filter by rememberSaveable { mutableStateOf(FlowFilter.ANY) }
    // A flow shows when one of its lines matches (its name is on its start line); the last list stays while the next is read.
    val list by produceState<FlowList?>(null, min, query, filter) {
        Inspector.tail { it.flows(min, query.trim(), filter, Inspector.startedAt) }.collect { value = it }
    }
    Page("Inspector", INSPECTOR, actions = {
        IconAction(Lucide.Share2, { scope.launch { shareLogs(context) } }, "Share the log file", Modifier.testTag("inspector.share"), kind = IconActionKind.Plain)
    }) { padding ->
        LazyColumn(
            contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 16.dp),
            verticalArrangement = Arrangement.spacedBy(3.dp),
        ) {
            item(key = "head", contentType = "head") {
                Column(Modifier.padding(bottom = 4.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    list?.let { LiveLine(it, Modifier.padding(horizontal = 12.dp)) }
                    PillSearch(query, "Search flows, lines, fields", "inspector.search", Modifier.padding(horizontal = 8.dp)) { query = it }
                    ChipRow {
                        LEVELS.forEach { (level, label) -> PickChip(min == level, label, "inspector.level.${level.name.lowercase()}") { min = level } }
                        ChipDivider()
                        val counts = list
                        OUTCOMES.forEach { (f, label) ->
                            val count = counts?.let { c -> if (f == FlowFilter.FAILED) c.failed else if (f == FlowFilter.RUNNING) c.running else c.slow }
                            val text = if (f == FlowFilter.SLOW && counts != null) "$label ≥ ${durationText(counts.slowMs)}" else label
                            // A second tap on the picked chip goes back to every outcome.
                            PickChip(filter == f, text, "inspector.filter.${f.name.lowercase()}", count) {
                                filter = if (filter == f) FlowFilter.ANY else f
                            }
                        }
                    }
                }
            }
            val shown = list ?: return@LazyColumn
            if (shown.flows.isEmpty()) {
                item(key = "empty", contentType = "empty") {
                    Box(Modifier.fillMaxWidth(), Alignment.Center) {
                        if (shown.total == 0u) EmptyView(Lucide.SquareActivity, "No flows yet", message = "Flows appear here as the app works.")
                        else EmptyView(Lucide.Search, "No flows match", message = "Try another word, a lower level or another outcome.")
                    }
                }
                return@LazyColumn
            }
            val now = System.currentTimeMillis()
            shown.flows.groupBy { bandOf(it, now) }.entries.forEachIndexed { gi, (band, members) ->
                item(key = "band.$band", contentType = "band") { BandHeader(band, members, gi == 0) }
                members.forEachIndexed { i, f ->
                    item(key = f.id, contentType = "flow") { FlowCard(f, flowSegment(i, members.lastIndex)) }
                }
            }
        }
    }
}

private val OUTCOMES = listOf(FlowFilter.FAILED to "Failed", FlowFilter.RUNNING to "Running", FlowFilter.SLOW to "Slow")

private const val RUNNING_BAND = "Running"

/** Running first, then by when it started: last 15 minutes, earlier today, then by day. */
private fun bandOf(f: FlowSummary, now: Long): String {
    if (f.state == FlowState.RUNNING) return RUNNING_BAND
    // A time ahead of the clock (it was set back since) counts as now.
    val start = minOf(f.startT, now)
    val day = epochDayOf(start)
    return when (epochDayOf(now) - day) {
        0 -> if (now - start < 15 * 60_000) "Last 15 minutes" else "Earlier today"
        1 -> "Yesterday"
        in 2..6 -> formatDay(day, "EEEE")
        else -> formatDay(day, "EEE d MMM")
    }
}

@Composable
private fun LiveLine(list: FlowList, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        LivePulse(AppTheme.tones.success.base)
        Text(
            buildAnnotatedString {
                append("Live · ${list.total} flows")
                if (list.failed > 0u) withStyle(SpanStyle(color = AppTheme.tones.danger.base, fontWeight = FontWeight.SemiBold)) { append(" · ${list.failed} failed") }
            },
            style = MaterialTheme.typography.bodySmall.nums(),
            color = scheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun BandHeader(band: String, members: List<FlowSummary>, first: Boolean) {
    val scheme = MaterialTheme.colorScheme
    val failed = members.count { it.state == FlowState.FAILED }
    Row(
        Modifier.padding(start = 10.dp, end = 10.dp, top = if (first) 10.dp else 14.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (band == RUNNING_BAND) LivePulse(AppTheme.tones.accentTone.base)
        Text(
            buildAnnotatedString {
                append(band)
                withStyle(SpanStyle(color = scheme.onSurfaceVariant, fontWeight = FontWeight.Medium)) {
                    append("  ${members.size}")
                    if (failed > 0) withStyle(SpanStyle(color = AppTheme.tones.danger.base, fontWeight = FontWeight.SemiBold)) { append(" · $failed failed") }
                }
            },
            style = MaterialTheme.typography.titleSmall.nums(),
        )
    }
}

/** Glyph, name, clock and id, route pills and the last warning; the time and a log-scale bar on the right. */
@Composable
private fun FlowCard(f: FlowSummary, shape: Shape) {
    val nav = LocalNav.current
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val running = f.state == FlowState.RUNNING
    Surface(
        { nav.push(Route.FlowLog(f.id)) },
        Modifier.fillMaxWidth().testTag("inspector.flow.${f.id}"),
        shape = shape,
        color = if (running) tones.accentTone.subtle else AppTheme.colors.card,
    ) {
        Row(Modifier.padding(start = 12.dp, end = 14.dp, top = 11.dp, bottom = 11.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            FlowGlyph(f.state, 38.dp)
            Column(Modifier.weight(1f)) {
                Text(f.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("${clock(f.startT)} · ${f.id.take(8)} · ${f.lines} lines", style = MaterialTheme.typography.bodySmall.nums(), color = scheme.onSurfaceVariant, maxLines = 1)
                val outcome = f.outcome.takeIf { f.state == FlowState.FAILED }
                val quiet = when (f.state) {
                    FlowState.CANCELLED -> "cancelled"
                    FlowState.CUT_OFF -> "cut off"
                    else -> null
                }
                if (f.route != null || f.fallback != null || outcome != null || quiet != null) {
                    FlowRow(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(5.dp), verticalArrangement = Arrangement.spacedBy(5.dp)) {
                        f.route?.let {
                            FlowPill(
                                it,
                                tone = if (f.source == DataSource.VITIAN) tones.accentTone else null,
                                icon = routeIcon(f.routeKind, f.source),
                            )
                        }
                        if (f.fallback != null) FlowPill("Fallback", tones.warning, Lucide.Split)
                        outcome?.let { FlowPill(it, tones.danger) }
                        quiet?.let { FlowPill(it) }
                    }
                }
                f.lastWarning?.let {
                    Text(
                        it,
                        Modifier.padding(top = 5.dp),
                        style = MaterialTheme.typography.bodySmall,
                        color = if (f.state == FlowState.FAILED) tones.danger.base else tones.warning.base,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Column(horizontalAlignment = Alignment.End) {
                val style = MaterialTheme.typography.labelLarge.nums(fontWeight = FontWeight.SemiBold)
                val ms = f.ms
                when {
                    ms != null -> Text(durationText(ms), style = style, maxLines = 1)
                    running -> Text(durationText(rememberNow(1_000).value - f.startT), style = style, maxLines = 1)
                }
                DurationBar(f, Modifier.padding(top = 6.dp))
            }
        }
    }
}

/** 58 dp, log-scaled to 30 s: red when it failed, amber when slow; moving while it runs. */
@Composable
private fun DurationBar(f: FlowSummary, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val bar = modifier.width(58.dp).height(4.dp).clip(MaterialTheme.shapes.extraSmall)
    if (f.state == FlowState.RUNNING) {
        LinearProgressIndicator(bar, color = AppTheme.tones.accentTone.base, trackColor = scheme.surfaceContainerHighest)
        return
    }
    val ms = f.ms ?: return
    val color: Color = when {
        f.state == FlowState.FAILED -> AppTheme.tones.danger.base
        f.slow -> AppTheme.tones.warning.base
        else -> scheme.outline
    }
    val fraction = (log10(ms + 1.0) / log10(30_000.0)).toFloat().coerceIn(0.06f, 1f)
    Box(bar.background(scheme.surfaceContainerHighest)) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(fraction).background(color, MaterialTheme.shapes.extraSmall))
    }
}
