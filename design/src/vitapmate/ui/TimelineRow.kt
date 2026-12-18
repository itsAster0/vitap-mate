package vitapmate.ui

import androidx.compose.animation.core.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.platform.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.background
import androidx.compose.material3.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import vitapmate.core.TimeBlock
import vitapmate.core.TimePhase
import vitapmate.core.UiNodeKind
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun TimelineRow(
    row: UiNodeKind.TimelineRow,
    modifier: Modifier,
    onOpen: () -> Unit,
    content: (@Composable () -> Unit)?,
) {
    val slot = row.block
    val state = row.phase
    val minuteNow = row.minute
    val first = row.first
    val last = row.last
    val muted = row.muted
    val h24 = is24Hour()
    val timeWidth = timeColumnWidth(h24)
    val shape = connected(if (first) 0 else 1, 1 + (if (first) 0 else 1) + (if (last) 0 else 1),
        AppTheme.shapes.cornerRadius(22.dp), AppTheme.shapes.cornerRadius(6.dp), vertical = true)
    val shapes = ListItemDefaults.shapes(shape = shape)
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val live = state == TimePhase.NOW
    val text = if (muted) scheme.onSurfaceVariant else scheme.onSurface
    val tone = slot.tone.tone()
    val rail = if (state == TimePhase.DONE) tones.accent else scheme.outlineVariant
    val through = if (live && minuteNow != null && slot.end > slot.start) {
        animateFloatAsState(
            ((minuteNow - slot.start).toFloat() / (slot.end - slot.start)).coerceIn(0f, 1f),
            MaterialTheme.motionScheme.slowSpatialSpec(),
        ).value
    } else 0f
    val liveFill = tones.accentTone.subtle
    val liveProgress = tones.accent.copy(alpha = 0.16f)
    Row(
        modifier
            .drawBehind {
                val top = if (first) NodeCentre.toPx() else 0f
                val bottom = if (last) NodeCentre.toPx() else size.height
                drawRect(rail, Offset((timeWidth + RailGap + RailX).toPx() - 1.dp.toPx(), top), Size(2.dp.toPx(), bottom - top))
            }
            .then(if (!last) Modifier.padding(bottom = ListItemDefaults.SegmentedGap) else Modifier),
    ) {
        Column(Modifier.width(timeWidth).padding(top = NodeTop)) {
            Text(clock(slot.start, h24), Modifier.fitDown(), maxLines = 1, softWrap = false, style = MaterialTheme.typography.labelLargeEmphasized.nums(), color = text)
            Text(clock(slot.end, h24), Modifier.fitDown(), maxLines = 1, softWrap = false, style = MaterialTheme.typography.bodySmall.nums(), color = scheme.onSurfaceVariant)
            if (!row.quiet) Countdown(state, slot, minuteNow)
        }
        Node(state, Modifier.padding(start = RailGap, top = NodeTop, end = Rail - NodeSize + 6.dp))
        SegmentedListItem(
            onClick = onOpen,
            shapes = shapes,
            modifier = Modifier.weight(1f).then(
                if (live) Modifier.drawBehind {
                    val outline = shapes.shape.createOutline(size, layoutDirection, this)
                    drawOutline(outline, liveFill)
                    clipRect(right = size.width * through) { drawOutline(outline, liveProgress) }
                } else Modifier,
            ),
            colors = ListItemDefaults.segmentedColors(containerColor = if (live) Color.Transparent else scheme.surfaceContainerLow),
            onLongClickLabel = null,
            supportingContent = {
                Column {
                    Text(slot.subtitle, maxLines = 1, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
                    if (content != null) {
                        Spacer(Modifier.height(8.dp))
                        content()
                    }
                }
            },
            trailingContent = if (slot.value.isBlank() && slot.caption.isBlank()) null else ({ ValueBadge(slot.value, slot.caption, tone, live, muted) }),
        ) {
            Text(slot.title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmallEmphasized, color = text)
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ValueBadge(room: String, block: String, tone: Tone, live: Boolean, muted: Boolean) {
    val scheme = MaterialTheme.colorScheme
    val ink = if (live) scheme.surface else if (muted) scheme.onSurfaceVariant else tone.onSubtle
    Column(
        Modifier
            .size(58.dp)
            .background(if (live) tone.base else if (muted) scheme.surfaceContainerHigh else tone.subtle, AppTheme.shapes.largeIncreased)
            .padding(horizontal = 5.dp)
            ,
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (room.isNotBlank()) {
            Text(room, Modifier.fitDown(), maxLines = 1, softWrap = false, style = MaterialTheme.typography.titleSmallEmphasized.nums(fontWeight = FontWeight.W800), color = ink)
        }
        if (block.isNotBlank()) {
            Text(block, Modifier.fitDown(), maxLines = 1, softWrap = false, style = MaterialTheme.typography.labelSmall, color = ink.copy(alpha = 0.85f))
        }
    }
}

private class NodeLatch(var last: TimePhase) {
    var transitioned = false
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Node(state: TimePhase, modifier: Modifier = Modifier) {
    val accent = AppTheme.tones.accent
    val onAccent = AppTheme.tones.onAccent
    val surface = MaterialTheme.colorScheme.surface
    val outline = MaterialTheme.colorScheme.outlineVariant
    val ping = if (state == TimePhase.NOW) {
        rememberInfiniteTransition("now").animateFloat(0f, 1f, infiniteRepeatable(tween(Motion.PULSE, easing = EaseOutQuint), RepeatMode.Restart), "ping").value
    } else 0f
    val latch = remember { NodeLatch(state) }
    if (state != latch.last) latch.transitioned = true
    val scaleMod = if (latch.transitioned) {
        val pop = remember { Animatable(1f) }
        val spring = MaterialTheme.motionScheme.fastSpatialSpec<Float>()
        LaunchedEffect(state) {
            if (state == latch.last) return@LaunchedEffect
            latch.last = state
            pop.snapTo(0.4f)
            pop.animateTo(1f, spring)
        }
        Modifier.graphicsLayer { scaleX = pop.value; scaleY = pop.value }
    } else Modifier
    Box(
        modifier
            .size(NodeSize)
            .then(scaleMod)
            .then(if (state == TimePhase.NOW) Modifier.semantics { contentDescription = "Now" } else Modifier)
            .drawBehind {
                val r = size.minDimension / 2
                when (state) {
                    TimePhase.DONE -> drawCircle(accent, r)
                    TimePhase.NOW -> {
                        if (ping > 0f) drawCircle(accent.copy(alpha = 0.35f * (1f - ping)), r + 4.dp.toPx() + ping * 8.dp.toPx())
                        drawCircle(surface, r + 4.dp.toPx())
                        drawCircle(accent.copy(alpha = 0.28f), r + 4.dp.toPx())
                        drawCircle(accent, r)
                        drawCircle(onAccent, 3.dp.toPx())
                    }
                    TimePhase.NEXT -> {
                        drawCircle(surface, r)
                        drawCircle(accent, r - 1.5.dp.toPx(), style = Stroke(3.dp.toPx()))
                    }
                    TimePhase.LATER -> {
                        drawCircle(surface, 6.dp.toPx())
                        drawCircle(outline, 5.dp.toPx(), style = Stroke(2.dp.toPx()))
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        if (state == TimePhase.DONE) Icon(Lucide.Check, "Done", Modifier.size(11.dp), tint = onAccent)
    }
}

@Composable
fun timeColumnWidth(h24: Boolean): Dp {
    val style = MaterialTheme.typography.labelLargeEmphasized.nums()
    val measurer = rememberTextMeasurer()
    return with(LocalDensity.current) { remember(h24, style, this) { measurer.measure(clock(23 * 60, h24), style).size.width.toDp() } }
}

internal val Rail = 22.dp
internal val RailGap = 6.dp
internal val RailX = 9.dp
private val NodeTop = 13.dp
private val NodeSize = 18.dp
private val NodeCentre = NodeTop + NodeSize / 2

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Countdown(state: TimePhase, slot: TimeBlock, minuteNow: Int?) {
    val scheme = MaterialTheme.colorScheme
    // No space in "1h30m", so it shrinks less to the clock's width.
    fun span(m: Int) = compactMinutes(m).replace(" ", "")
    val (text, accent) = when {
        state == TimePhase.DONE && minuteNow != null -> return
        state == TimePhase.NOW && minuteNow != null -> "${span(slot.end - minuteNow)} left" to true
        state == TimePhase.NEXT && minuteNow != null -> "in ${span(slot.start - minuteNow)}" to true
        state == TimePhase.LATER && minuteNow != null -> "in ${span(slot.start - minuteNow)}" to false
        else -> span(slot.end - slot.start) to false
    }
    Text(
        text,
        Modifier.padding(top = 4.dp).fitDown(),
        maxLines = 1,
        softWrap = false,
        style = (if (accent) MaterialTheme.typography.labelMediumEmphasized else MaterialTheme.typography.labelMedium).nums(),
        color = if (accent) scheme.primary else scheme.onSurfaceVariant,
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun TimelineGap(gap: UiNodeKind.TimelineGap, modifier: Modifier) {
    val timeWidth = timeColumnWidth(is24Hour())
    val isNow = gap.active
    val done = gap.done
    val scheme = MaterialTheme.colorScheme
    val color = if (isNow) scheme.primary else scheme.onSurfaceVariant
    val rail = if (done) AppTheme.tones.accent else scheme.outlineVariant
    Row(
        modifier
            .fillMaxWidth()
            .drawBehind {
                val x = (timeWidth + RailGap + RailX).toPx()
                val dash = PathEffect.dashPathEffect(floatArrayOf(3.dp.toPx(), 4.dp.toPx()))
                drawLine(rail, Offset(x, 0f), Offset(x, size.height), 2.dp.toPx(), pathEffect = dash)
            }
            .padding(start = timeWidth + RailGap, end = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(Rail).padding(vertical = 9.dp)) {
            Box(Modifier.offset(x = RailX - 10.dp).size(20.dp).background(scheme.surface, AppTheme.shapes.pill), Alignment.Center) {
                Icon(scriptIcon(gap.icon), null, Modifier.size(14.dp), tint = color)
            }
        }
        Spacer(Modifier.width(14.dp))
        Text(
            buildAnnotatedString {
                withStyle(SpanStyle(fontWeight = FontWeight.W600, color = if (isNow) color else scheme.onSurface)) { append(gap.label) }
                append("  ·  "); append(gap.hint)
            },
            Modifier.weight(1f, fill = false),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodyMedium.nums(),
            color = color,
        )
    }
}
