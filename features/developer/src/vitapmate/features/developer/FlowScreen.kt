package vitapmate.features.developer

import android.content.Context
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Hourglass
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Route
import com.composables.icons.lucide.Share2
import com.composables.icons.lucide.Split
import kotlinx.coroutines.launch
import vitapmate.core.DataSource
import vitapmate.core.FlowDetail
import vitapmate.core.FlowState
import vitapmate.core.FlowTick
import vitapmate.core.LineSource
import vitapmate.core.LogLevel
import vitapmate.core.LogLine
import vitapmate.core.LogOrigin
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.ui.AppTheme
import vitapmate.ui.IconAction
import vitapmate.ui.Page
import vitapmate.ui.ToastTone
import vitapmate.ui.copyText
import vitapmate.ui.durationText
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.rememberNow
import vitapmate.ui.showToast
import vitapmate.ui.system.IconActionKind

/** A pause this long or more between two shown lines gets a "4.1 s later" marker. */
private const val GAP_MS = 1_000L

@Composable
fun FlowScreen(flow: String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var min by rememberSaveable { mutableStateOf(LogLevel.TRACE) }
    var source by rememberSaveable { mutableStateOf(LineSource.BOTH) }
    var query by rememberSaveable { mutableStateOf("") }
    val detail by produceState<FlowDetail?>(null, flow, min, source, query) {
        Inspector.tail { it.flow(flow, min, query.trim(), source, Inspector.startedAt) }.collect { value = it }
    }
    LaunchedEffect(flow) { Log.info("ui.inspector", "open flow", flow) }
    val summary = detail?.summary
    val shown = detail?.lines.orEmpty()
    Page(summary?.name ?: flow, "inspector.flow", actions = {
        IconAction(Lucide.Copy, { copyLines(context, flow, shown) }, "Copy all lines", Modifier.testTag("inspector.copy"), kind = IconActionKind.Plain)
        IconAction(Lucide.Share2, { scope.launch { shareLogs(context) } }, "Share the log file", Modifier.testTag("inspector.share"), kind = IconActionKind.Plain)
    }) { padding ->
        LazyColumn(contentPadding = PaddingValues(top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding() + 16.dp)) {
            item(key = "head", contentType = "head") {
                Column(Modifier.padding(bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text("${flow.take(8)}${summary?.let { " · started ${clock(it.startT)}" }.orEmpty()}", Modifier.padding(horizontal = 20.dp), style = MaterialTheme.typography.bodySmall.nums(), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    detail?.let { SummaryCard(it, Modifier.padding(horizontal = 16.dp)) }
                    PillSearch(query, "Search this flow", "inspector.flow.search", Modifier.padding(horizontal = 16.dp), compact = true) { query = it }
                    ChipRow(Modifier.padding(horizontal = 8.dp)) {
                        SOURCES.forEach { (s, label) -> PickChip(source == s, label, "inspector.flow.source.${s.name.lowercase()}") { source = s } }
                        ChipDivider()
                        LEVELS.forEach { (level, label) -> PickChip(min == level, label, "inspector.flow.level.${level.name.lowercase()}") { min = level } }
                    }
                }
            }
            val s = summary ?: return@LazyColumn
            if (shown.isEmpty()) {
                item(key = "none", contentType = "none") {
                    Column(Modifier.fillMaxWidth().padding(vertical = 32.dp, horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        Text("No lines match", style = MaterialTheme.typography.titleMedium)
                        Text("Try All levels or both sources.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
                    }
                }
            }
            shown.forEachIndexed { i, line ->
                val gap = if (i == 0) 0L else line.t - shown[i - 1].t
                if (gap >= GAP_MS) item(key = "gap.$i", contentType = "gap") { GapRow(gap) }
                item(key = "line.$i", contentType = "line") { LineRow(line, line.t - s.startT, i == 0, Modifier.testTag("inspector.line.$i")) }
            }
            if (s.state == FlowState.RUNNING) {
                item(key = "live", contentType = "live") {
                    Row(Modifier.padding(start = 72.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        LivePulse(AppTheme.tones.accentTone.base)
                        Text("Live · new lines appear as they arrive", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
        }
    }
}

private val SOURCES = listOf(LineSource.BOTH to "Both", LineSource.KOTLIN to "Kotlin", LineSource.RUST to "Rust")

/** How it went, the route it took, its time, and a tick for every line it logged. */
@Composable
private fun SummaryCard(detail: FlowDetail, modifier: Modifier) {
    val s = detail.summary
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val running = s.state == FlowState.RUNNING
    val now by rememberNow(if (running) 1_000 else 60_000)
    val last = detail.ticks.maxOfOrNull { it.offsetMs } ?: 0L
    val total = (s.ms ?: if (running) now - s.startT else last).coerceAtLeast(last).coerceAtLeast(1L)
    Column(modifier.fillMaxWidth().background(AppTheme.colors.card, AppTheme.shapes.extraLarge).padding(start = 14.dp, end = 14.dp, top = 14.dp, bottom = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            FlowGlyph(s.state, 40.dp)
            Column(Modifier.weight(1f)) {
                val head = flowHead(s.state) + if (s.state == FlowState.FAILED) s.outcome?.let { " · $it" }.orEmpty() else ""
                Text(head, style = MaterialTheme.typography.titleMedium, color = if (s.state == FlowState.FAILED) tones.danger.base else scheme.onSurface)
                Text(
                    s.lastWarning ?: "${s.lines} lines · no warnings",
                    style = MaterialTheme.typography.bodySmall,
                    color = if (s.lastWarning != null) tones.warning.base else scheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(durationText(total), style = MaterialTheme.typography.headlineSmall.nums(fontWeight = FontWeight.SemiBold))
        }
        FlowRow(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val route = s.route
            if (route != null) {
                FlowPill(
                    route,
                    tone = if (s.source == DataSource.VITIAN) tones.accentTone else null,
                    icon = routeIcon(s.routeKind, s.source),
                )
            } else {
                FlowPill("No VTOP call")
            }
            s.fallback?.let { FlowPill(it, tones.warning, Lucide.Split) }
            FlowPill("${s.lines} lines")
            if (running) FlowPill("Live", tones.accentTone, lead = { LivePulse(tones.accentTone.base, Modifier.size(6.dp)) })
        }
        Timeline(detail.ticks, total, Modifier.padding(top = 12.dp))
        Row(Modifier.fillMaxWidth().padding(top = 2.dp)) {
            val axis = MaterialTheme.typography.labelSmall.nums()
            Text("0", style = axis, color = scheme.onSurfaceVariant)
            Spacer(Modifier.weight(1f))
            Text(durationText(total), style = axis, color = scheme.onSurfaceVariant)
        }
    }
}

/** A thin track with a tick where each line landed; warnings and errors stand taller. */
@Composable
private fun Timeline(ticks: List<FlowTick>, total: Long, modifier: Modifier) {
    val track = MaterialTheme.colorScheme.surfaceContainerHighest
    val colors = levelColors()
    val label = "${ticks.size} lines over ${durationText(total)}"
    Canvas(modifier.fillMaxWidth().height(18.dp).clearAndSetSemantics { contentDescription = label }) {
        val mid = size.height / 2
        drawRoundRect(track, Offset(0f, mid - 2.dp.toPx()), Size(size.width, 4.dp.toPx()), CornerRadius(2.dp.toPx()))
        val w = 3.dp.toPx()
        ticks.forEach { tick ->
            val big = tick.level >= LogLevel.WARN
            val h = (if (big) 16.dp else 11.dp).toPx()
            val x = (size.width - w) * (tick.offsetMs.toFloat() / total).coerceIn(0f, 1f)
            drawRoundRect(colors.of(tick.level, tick.route), Offset(x, mid - h / 2), Size(if (big) w * 1.3f else w, h), CornerRadius(w / 2))
        }
    }
}

/** Each level's colour on the rail and timeline; route lines take the accent. */
private class LevelColors(val trace: Color, val debug: Color, val info: Color, val warn: Color, val error: Color, val route: Color) {
    fun of(level: LogLevel, isRoute: Boolean): Color = when {
        level == LogLevel.ERROR -> error
        level == LogLevel.WARN -> warn
        isRoute -> route
        level == LogLevel.INFO -> info
        level == LogLevel.DEBUG -> debug
        else -> trace
    }
}

@Composable
private fun levelColors(): LevelColors {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    return LevelColors(scheme.outlineVariant, scheme.outline, scheme.onSurfaceVariant, tones.warning.base, tones.danger.base, tones.accentTone.base)
}

/** "+Δ" offset, a rail dot in the level's colour, then the line: origin, src, level, message and wrapped fields. Tap copies it. */
@Composable
private fun LineRow(line: LogLine, offset: Long, first: Boolean, modifier: Modifier) {
    val context = LocalContext.current
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val rail = scheme.outlineVariant
    val dot = levelColors().of(line.level, line.route)
    val bg = MaterialTheme.colorScheme.background
    val fill = when {
        line.level == LogLevel.ERROR -> tones.danger.subtle
        line.level == LogLevel.WARN -> tones.warning.subtle
        line.route -> tones.accentTone.subtle
        else -> Color.Transparent
    }
    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min).padding(start = 8.dp, end = 12.dp)) {
        Text(
            offsetText(offset),
            Modifier.width(52.dp).padding(top = 10.dp),
            style = MaterialTheme.typography.labelSmall.nums(),
            color = if (offset <= 0) scheme.outline else scheme.onSurfaceVariant,
            textAlign = TextAlign.End,
            maxLines = 1,
        )
        Box(
            Modifier.padding(horizontal = 6.dp).width(14.dp).fillMaxHeight().drawBehind {
                val x = 7.dp.toPx()
                val top = if (first) 17.dp.toPx() else 0f
                drawLine(rail, Offset(x, top), Offset(x, size.height), 2.dp.toPx())
                drawCircle(bg, 8.dp.toPx(), Offset(x, 17.dp.toPx()))
                drawCircle(dot, 5.dp.toPx(), Offset(x, 17.dp.toPx()))
            },
        )
        Column(
            modifier.weight(1f).padding(vertical = 2.dp).clip(AppTheme.shapes.tile).background(fill)
                .clickable { if (context.copyText("log line", lineText(line))) showToast("Copied", "${line.src}: ${line.msg}".take(80), tone = ToastTone.Success) }
                .padding(start = 10.dp, end = 10.dp, top = 6.dp, bottom = 8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                OriginBadge(line.origin)
                Text(line.src, Modifier.weight(1f), style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                LevelTag(line)
            }
            val quiet = line.level <= LogLevel.DEBUG
            Text(
                line.msg,
                Modifier.padding(top = 1.dp),
                style = MaterialTheme.typography.bodyMedium.nums(fontWeight = if (quiet) FontWeight.Normal else FontWeight.Medium),
                color = if (quiet) scheme.onSurfaceVariant else scheme.onSurface,
            )
            if (line.fields.isNotEmpty()) {
                FlowRow(Modifier.padding(top = 6.dp), horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    line.fields.entries.sortedBy { it.key }.forEach { (k, v) -> FieldChip(k, v) }
                }
            }
        }
    }
}

/** K for a Kotlin line, R for a Rust one. */
@Composable
private fun OriginBadge(origin: LogOrigin) {
    val kotlin = origin == LogOrigin.KOTLIN
    val tone = if (kotlin) AppTheme.tones.accentTone else AppTheme.tones.lab
    Box(Modifier.size(16.dp).background(tone.subtle, RoundedCornerShape(AppTheme.shapes.cornerRadius(5.dp))), Alignment.Center) {
        Text(
            if (kotlin) "K" else "R",
            Modifier.clearAndSetSemantics { contentDescription = if (kotlin) "Kotlin" else "Rust" },
            style = MaterialTheme.typography.labelSmall.copy(fontSize = 9.5.sp, lineHeight = 10.sp, fontWeight = FontWeight.ExtraBold),
            color = tone.onSubtle,
        )
    }
}

/** WARN / ERROR, a route mark, or the quiet levels' names; info stays bare. */
@Composable
private fun LevelTag(line: LogLine) {
    val tones = AppTheme.tones
    val (text, tone) = when {
        line.level == LogLevel.ERROR -> "ERROR" to tones.danger
        line.level == LogLevel.WARN -> "WARN" to tones.warning
        line.route -> null to tones.accentTone
        line.level == LogLevel.INFO -> return
        else -> line.level.name to neutralTone
    }
    Row(Modifier.background(tone.subtle, RoundedCornerShape(AppTheme.shapes.cornerRadius(5.dp))).padding(horizontal = 5.dp, vertical = 1.dp), verticalAlignment = Alignment.CenterVertically) {
        if (text == null) Icon(Lucide.Route, "Route", Modifier.size(11.dp), tint = tone.base)
        else Text(text, style = MaterialTheme.typography.labelSmall.copy(fontSize = 10.sp, fontWeight = FontWeight.ExtraBold, letterSpacing = 0.5.sp), color = tone.onSubtle)
    }
}

@Composable
private fun FieldChip(key: String, value: String) {
    val scheme = MaterialTheme.colorScheme
    Text(
        buildAnnotatedString {
            withStyle(SpanStyle(color = scheme.onSurfaceVariant)) { append(key) }
            append(" ")
            append(value)
        },
        Modifier.background(scheme.surfaceContainerHighest, AppTheme.shapes.extraSmall).padding(horizontal = 6.dp, vertical = 2.dp),
        style = MaterialTheme.typography.labelSmall.nums(fontSize = 11.sp),
        color = scheme.onSurface,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

/** A dashed stretch of rail: "4.1 s later". */
@Composable
private fun GapRow(gap: Long) {
    val scheme = MaterialTheme.colorScheme
    val rail = scheme.outlineVariant
    Row(Modifier.fillMaxWidth().height(26.dp).padding(start = 8.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Spacer(Modifier.width(52.dp))
        Box(
            Modifier.padding(horizontal = 6.dp).width(14.dp).fillMaxHeight().drawBehind {
                val x = 7.dp.toPx()
                drawLine(rail, Offset(x, 0f), Offset(x, size.height), 2.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx())))
            },
        )
        Icon(Lucide.Hourglass, null, Modifier.padding(start = 10.dp).size(12.dp), tint = scheme.onSurfaceVariant)
        Text("${durationText(gap)} later", Modifier.padding(start = 5.dp), style = MaterialTheme.typography.labelMedium.nums(), color = scheme.onSurfaceVariant)
    }
}

private fun copyLines(context: Context, flow: String, lines: List<LogLine>) {
    if (context.copyText("flow $flow", lines.joinToString("\n", transform = ::lineText))) showToast("Copied", "${lines.size} lines of flow $flow", tone = ToastTone.Success)
}
