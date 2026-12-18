package vitapmate.ui

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import vitapmate.observability.trace
import vitapmate.core.TimeBlock
import vitapmate.core.TimeColumn
import kotlin.math.floor
import vitapmate.data.istDay
import vitapmate.data.istMinute

private val GUTTER = 32.dp
private val HEADER = 60.dp
private val NOTE = 14.dp
private val HOUR = 80.dp
private val MIN_DAY = 108.dp
private val GRID_TOP = 10.dp
private class Block(val slot: TimeBlock, val column: Int)

@Composable
internal fun TimeGrid(days: List<TimeColumn>, modifier: Modifier, onOpen: (TimeBlock) -> Unit) {
    val now = rememberNow()
    val h24 = is24Hour()
    val scheme = MaterialTheme.colorScheme
    val today = istDay(now.value)
    val todayIndex = days.indexOfFirst { it.day == today }
    val blocks = remember(days) {
        days.flatMapIndexed { col, day -> day.blocks.filter { it.start in 0..1439 && it.end in (it.start + 1)..1440 }.map { Block(it, col) } }
    }
    if (blocks.isEmpty()) return
    val start = blocks.minOf { it.slot.start } / 60 * 60
    val end = (blocks.maxOf { it.slot.end } + 59) / 60 * 60
    val gridHeight = HOUR * ((end - start) / 60f)
    fun yOf(minute: Int): Dp = HOUR * ((minute - start) / 60f)
    val liveSlot by remember(blocks, todayIndex) {
        derivedStateOf {
            val m = istMinute(now.value)
            if (todayIndex < 0) null else blocks.firstOrNull { it.column == todayIndex && it.slot.start <= m && it.slot.end > m }?.slot
        }
    }
    val notes = days.mapNotNull { it.note }
    val headerHeight = HEADER + if (notes.isEmpty()) 0.dp else NOTE
    val bottom = LocalContentPadding.current.calculateBottomPadding()

    val topRadius = AppTheme.shapes.cornerRadius(24.dp)
    Card(
        modifier.fillMaxSize().padding(start = 4.dp, top = 4.dp, end = 4.dp),
        shape = RoundedCornerShape(topStart = topRadius, topEnd = topRadius, bottomStart = 0.dp, bottomEnd = 0.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        BoxWithConstraints(Modifier.fillMaxSize().padding(end = 4.dp)) {
            val dayWidth = max(MIN_DAY, (maxWidth - GUTTER) / days.size)
            val gridWidth = dayWidth * days.size
            val viewport = maxWidth - GUTTER
            val density = LocalDensity.current
            val horizontal = rememberScrollState(
                with(density) {
                    if (todayIndex < 0) 0 else (dayWidth * todayIndex - (viewport - dayWidth) / 2).coerceIn(0.dp, max(0.dp, gridWidth - viewport)).roundToPx()
                },
            )
            val vertical = rememberScrollState(
                with(density) {
                    // Read without snapshot observation so the grid doesn't recompose every minute.
                    val m = istMinute(Snapshot.withoutReadObservation { now.value })
                    if (todayIndex >= 0 && m in start..end) max(0.dp, yOf(m) - HOUR).roundToPx() else 0
                },
            )
            val line = scheme.outlineVariant
            Column(Modifier.fillMaxSize()) {
                Row(Modifier.fillMaxWidth().height(headerHeight)) {
                    Spacer(Modifier.width(GUTTER))
                    Box(Modifier.weight(1f).fillMaxHeight().clipToBounds()) {
                        Row(
                            Modifier
                                .wrapContentWidth(Alignment.Start, unbounded = true)
                                .width(gridWidth)
                                .fillMaxHeight()
                                .offset { IntOffset(-horizontal.value, 0) },
                        ) {
                            for (day in days) {
                                DayHeader(
                                    name = day.label,
                                    date = day.day,
                                    isToday = day.day == today,
                                    count = blocks.count { it.column == days.indexOf(day) },
                                    // An empty note keeps every header aligned when one day has a note.
                                    note = if (notes.isEmpty()) null else day.note.orEmpty(),
                                    modifier = Modifier.width(dayWidth).fillMaxHeight(),
                                )
                            }
                        }
                    }
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(line))
                Row(Modifier.fillMaxWidth().weight(1f).verticalScroll(vertical).padding(top = GRID_TOP, bottom = bottom + 12.dp)) {
                    HourLabels(start, end, h24, ::yOf, if (todayIndex >= 0) now else null, Modifier.width(GUTTER).height(gridHeight + 8.dp))
                    val todayRadius = AppTheme.shapes.cornerRadius(12.dp)
                    Box(Modifier.weight(1f).horizontalScroll(horizontal)) {
                        Layout(
                            content = {
                                for (b in blocks) key(b.column, b.slot.onPress, b.slot.start) {
                                    GridBlock(b.slot, live = b.slot == liveSlot, height = blockHeight(b.slot, ::yOf), h24 = h24) { onOpen(b.slot) }
                                }
                            },
                            modifier = Modifier
                                .size(gridWidth, gridHeight + 8.dp)
                                .drawBehind {
                                    trace("time_grid.draw") {
                                        if (todayIndex >= 0) {
                                            drawRoundRect(
                                                scheme.surfaceContainerHigh,
                                                Offset(dayWidth.toPx() * todayIndex, 0f),
                                                Size(dayWidth.toPx(), gridHeight.toPx()),
                                                CornerRadius(todayRadius.toPx()),
                                            )
                                        }
                                        for (m in start..end step 60) drawRect(line, Offset(0f, yOf(m).toPx()), Size(size.width, 1.dp.toPx()))
                                        val m = istMinute(now.value)
                                        if (todayIndex >= 0 && m in start..end) drawRect(scheme.outline, Offset(0f, yOf(m).toPx() - 0.5.dp.toPx()), Size(size.width, 1.dp.toPx()))
                                    }
                                }
                                .drawWithContent {
                                    drawContent()
                                    val m = istMinute(now.value)
                                    if (todayIndex < 0 || m !in start..end) return@drawWithContent
                                    val y = yOf(m).toPx()
                                    val x = dayWidth.toPx() * todayIndex
                                    val dot = 8.dp.toPx()
                                    drawCircle(scheme.primary, dot / 2, Offset(x + dot / 2, y))
                                    drawRoundRect(scheme.primary, Offset(x + dot / 2, y - 1.dp.toPx()), Size(dayWidth.toPx() - dot / 2, 2.dp.toPx()), CornerRadius(1.dp.toPx()))
                                },
                        ) { measurables, constraints ->
                            trace("time_grid.layout") {
                                val placeables = measurables.mapIndexed { i, m ->
                                    m.measure(Constraints.fixed((dayWidth - 4.dp).roundToPx(), blockHeight(blocks[i].slot, ::yOf).roundToPx()))
                                }
                                layout(constraints.maxWidth, constraints.maxHeight) {
                                    placeables.forEachIndexed { i, p ->
                                        val b = blocks[i]
                                        p.place((dayWidth * b.column + 2.dp).roundToPx(), (yOf(b.slot.start) + 1.5.dp).roundToPx())
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private fun blockHeight(slot: TimeBlock, yOf: (Int) -> Dp): Dp = max(30.dp, yOf(slot.end) - yOf(slot.start) - 3.dp)

@Composable
private fun HourLabels(start: Int, end: Int, h24: Boolean, yOf: (Int) -> Dp, now: State<Long>?, modifier: Modifier) = Box(modifier) {
    val style = MaterialTheme.typography.labelSmall.nums()
    val color = MaterialTheme.colorScheme.onSurfaceVariant
    for (m in start..end step 60) {
        val h = if (h24) m / 60 else (m / 60 % 12).let { if (it == 0) 12 else it }
        Text("$h", Modifier.width(GUTTER - 8.dp).offset(y = yOf(m) - 7.dp), textAlign = TextAlign.End, style = style, color = color)
    }
    if (now != null) NowTime(now, start, end, h24, yOf)
}

/** "10:26" in a primary pill at the now line. Recomposes alone, once a minute, not the grid. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun NowTime(now: State<Long>, start: Int, end: Int, h24: Boolean, yOf: (Int) -> Dp) {
    val minute by remember(now) { derivedStateOf { istMinute(now.value) } }
    if (minute !in start..end) return
    val scheme = MaterialTheme.colorScheme
    Box(
        Modifier.width(GUTTER - 2.dp).layout { measurable, constraints ->
            val p = measurable.measure(constraints)
            layout(p.width, p.height) { p.place(0, yOf(minute).roundToPx() - p.height / 2) }
        },
        contentAlignment = Alignment.CenterEnd,
    ) {
        Text(
            clock(minute, h24).substringBefore(' '),
            Modifier.background(scheme.primary, AppTheme.shapes.pill).padding(horizontal = 3.dp, vertical = 1.dp).fitDown(),
            maxLines = 1,
            softWrap = false,
            style = MaterialTheme.typography.labelSmallEmphasized.nums(fontSize = 9.5.sp),
            color = scheme.onPrimary,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun DayHeader(name: String, date: Int?, isToday: Boolean, count: Int, note: String?, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    Column(
        modifier.clearAndSetSemantics {
            contentDescription = "$name${date?.let { " ${dayOfMonth(it)}" }.orEmpty()}, ${if (note.isNullOrEmpty()) "$count classes" else note}"
        },
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(name, style = MaterialTheme.typography.labelMedium, color = if (isToday) scheme.primary else scheme.onSurfaceVariant)
        if (date != null) {
            Spacer(Modifier.height(2.dp))
            Box(Modifier.size(30.dp).then(if (isToday) Modifier.background(scheme.primary, AppTheme.shapes.pill) else Modifier), Alignment.Center) {
                Text("${dayOfMonth(date)}", style = MaterialTheme.typography.titleSmallEmphasized.nums(), color = if (isToday) scheme.onPrimary else scheme.onSurface)
            }
        }
        if (note != null) {
            Text(note, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelSmall, color = AppTheme.tones.success.onSubtle)
        }
    }
}

/** One interval in the grid: the kind's quiet fill (opaque, so grid lines don't show through), solid while live. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun GridBlock(slot: TimeBlock, live: Boolean, height: Dp, h24: Boolean, onPress: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val tone = slot.tone.tone()
    val fill = if (live) tone.base else tone.subtle
    val ink = if (live) scheme.surface else scheme.onSurface
    val accent = if (live) scheme.surface else tone.onSubtle
    val muted = if (live) scheme.surface else scheme.onSurfaceVariant
    val nameLines = floor((height - 10.dp - 46.dp).value / 12f).toInt()
    fun short(m: Int) = clock(m, h24).substringBefore(' ')
    val blockRadius = AppTheme.shapes.cornerRadius(14.dp)
    PressScale(
        onPress,
        Modifier.fillMaxSize().testTag(slot.onPress.arg ?: slot.title),
        semanticsLabel = slot.label ?: "${slot.title}, ${clock(slot.start, h24)}, ${slot.value}",
        scale = 0.95f,
    ) {
        Column(
            Modifier
                .fillMaxSize()
                .drawBehind { drawRoundRect(fill, cornerRadius = CornerRadius(blockRadius.toPx())) }
                .padding(start = 9.dp, top = 5.dp, end = 4.dp, bottom = 4.dp),
        ) {
            val small = MaterialTheme.typography.labelSmall.nums(fontSize = 10.sp)
            Text(slot.subtitle, Modifier.fitDown(), maxLines = 1, softWrap = false, style = MaterialTheme.typography.labelMediumEmphasized.nums(fontSize = 12.sp), color = ink)
            Text(slot.value, maxLines = 1, overflow = TextOverflow.Clip, style = MaterialTheme.typography.labelMediumEmphasized.nums(fontSize = 11.5.sp), color = accent)
            Row(Modifier.fitDown(), verticalAlignment = Alignment.CenterVertically) {
                if (slot.prefix != null) {
                    Text(slot.prefix.orEmpty(), style = small, color = accent)
                } else if (slot.icon != null) {
                    Icon(scriptIcon(slot.icon.orEmpty()), null, Modifier.size(10.dp), tint = if (live) scheme.surface else tone.base)
                    Spacer(Modifier.width(2.dp))
                }
                Text("${short(slot.start)}–${short(slot.end)}", style = small, color = muted)
            }
            if (nameLines > 0) {
                Spacer(Modifier.height(2.dp))
                Text(slot.title, maxLines = nameLines, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelSmall.copy(fontSize = 10.sp, lineHeight = 12.sp), color = muted)
            }
        }
    }
}
