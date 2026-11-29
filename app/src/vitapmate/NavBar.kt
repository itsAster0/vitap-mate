package vitapmate

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import vitapmate.ui.Feature
import vitapmate.ui.rememberHaptics

private val BarHeight = 62.dp
private val BarPad = 5.dp

/**
 * Scroll-driven show/hide state for [NavBar]: slides down out of the way on scroll down and
 * returns on scroll up, settling cleanly to shown or hidden when a fling finishes.
 */
@Stable
class NavBarScrollState(private val scope: CoroutineScope) {
    /** Downward translation in px: 0 = visible, [limit] = hidden below the screen. */
    var offset by mutableFloatStateOf(0f)
        private set

    /** Maximum downward translation in px (set from the bar's layout height above bottom). */
    var limit by mutableFloatStateOf(0f)

    private var snapJob: Job? = null

    fun show() {
        snapJob?.cancel()
        offset = 0f
    }

    val connection: NestedScrollConnection = object : NestedScrollConnection {
        override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
            if (limit <= 0f) return Offset.Zero
            snapJob?.cancel()
            // Scrolling down (available.y < 0) hides the bar; scrolling up reveals it.
            offset = (offset - available.y).coerceIn(0f, limit)
            return Offset.Zero
        }

        override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity {
            if (limit <= 0f || offset <= 0f || offset >= limit) return Velocity.Zero
            val target = if (offset > limit * 0.5f) limit else 0f
            snapJob?.cancel()
            snapJob = scope.launch {
                val anim = Animatable(offset)
                anim.animateTo(target, spring(dampingRatio = 0.9f, stiffness = 1400f)) { offset = value }
            }
            return Velocity.Zero
        }
    }
}

@Composable
fun rememberNavBarScrollState(): NavBarScrollState {
    val scope = rememberCoroutineScope()
    return remember(scope) { NavBarScrollState(scope) }
}

/**
 * Floating pill navigation bar with a fluid sliding selection indicator.
 *
 * Every tab shows its icon above a compact label in an equal-width slot. Tapping any tab glides
 * both the pill and the tab pager straight to it; pressing and dragging horizontally across the
 * bar scrubs the pill and pages 1:1 in real time with a translucent liquid-glass lens and snaps
 * crisply on release. Long-pressing opens the tab editor ([onEdit]).
 */
@Composable
fun NavBar(
    tabs: List<Feature>,
    selectedIndex: Int,
    position: () -> Float,
    scroll: NavBarScrollState,
    onSelect: (Int) -> Unit,
    onScrubStart: () -> Unit,
    onScrub: (Float) -> Unit,
    onScrubEnd: (Int) -> Unit,
    onEdit: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (tabs.isEmpty()) return
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    val haptics = rememberHaptics()
    val scope = rememberCoroutineScope()

    val latestTabs by rememberUpdatedState(tabs)
    val latestSelected by rememberUpdatedState(selectedIndex)
    val latestPosition by rememberUpdatedState(position)
    val latestSelect by rememberUpdatedState(onSelect)
    val latestScrubStart by rememberUpdatedState(onScrubStart)
    val latestScrub by rememberUpdatedState(onScrub)
    val latestScrubEnd by rememberUpdatedState(onScrubEnd)
    val latestEdit by rememberUpdatedState(onEdit)

    var trackWidthPx by remember { mutableIntStateOf(0) }
    var dragging by remember { mutableStateOf(false) }
    var dragVelocity by remember { mutableFloatStateOf(0f) }

    // Smoothly lifts and illuminates the pill into a translucent glass lens while dragging.
    val dragLift by animateFloatAsState(
        if (dragging) 1f else 0f,
        spring(dampingRatio = 0.85f, stiffness = 1600f),
        label = "nav.dragLift",
    )

    // Balanced floating width: ~92 dp per tab for 2-3 tabs, up to 388 dp for 4-5 tabs.
    val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)

    // Subtle elevated pill at rest; crisp luminous glass rim when gliding or scrubbing.
    val barBg = scheme.surfaceContainerHigh.copy(alpha = if (dark) 0.96f else 0.97f)
    val barRim = scheme.outlineVariant.copy(alpha = if (dark) 0.55f else 0.65f)
    val restPillFill = if (dark) scheme.onSurface.copy(alpha = 0.13f) else scheme.primaryContainer.copy(alpha = 0.72f)
    val restPillRim = if (dark) scheme.onSurface.copy(alpha = 0.10f) else scheme.primary.copy(alpha = 0.16f)
    val glassRim = if (dark) scheme.onSurface.copy(alpha = 0.42f) else scheme.primary.copy(alpha = 0.52f)
    val activeTint = if (dark) scheme.onSurface else scheme.onPrimaryContainer
    val inactiveTint = scheme.onSurfaceVariant

    Surface(
        modifier = modifier
            .padding(horizontal = 12.dp)
            .widthIn(max = maxWidth)
            .fillMaxWidth()
            .height(BarHeight)
            .graphicsLayer { translationY = scroll.offset }
            .testTag("nav.bar"),
        shape = CircleShape,
        color = barBg,
        shadowElevation = 10.dp,
        tonalElevation = 2.dp,
    ) {
        Box(
            Modifier
                .fillMaxSize()
                .border(1.dp, barRim, CircleShape)
                .onSizeChanged { trackWidthPx = it.width }
                .pointerInput(tabs.size) {
                    val count = tabs.size
                    val last = count - 1
                    val slop = viewConfiguration.touchSlop * 0.65f
                    val longPressMs = viewConfiguration.longPressTimeoutMillis

                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        val padPx = BarPad.toPx()
                        val trackW = (trackWidthPx - padPx * 2f).coerceAtLeast(1f)
                        val slotWidth = trackW / count
                        fun xToPos(x: Float): Float = ((x - padPx - slotWidth * 0.5f) / slotWidth).coerceIn(0f, last.toFloat())
                        val downIndex = ((down.position.x - padPx) / slotWidth).toInt().coerceIn(0, last)

                        var isDragging = false
                        var longPressed = false
                        var cancelled = false
                        var anchorOffset = 0f
                        var currentDragPos = latestPosition().coerceIn(0f, last.toFloat())
                        var lastTickIndex = currentDragPos.roundToInt()
                        val tracker = VelocityTracker().apply { addPosition(down.uptimeMillis, down.position) }

                        val longPressJob = scope.launch {
                            delay(longPressMs)
                            if (!isDragging) {
                                longPressed = true
                                haptics.longPress()
                                latestEdit()
                            }
                        }

                        try {
                            while (true) {
                                val event = awaitPointerEvent(PointerEventPass.Main)
                                val change = event.changes.firstOrNull { it.id == down.id } ?: break
                                if (change.changedToUpIgnoreConsumed()) {
                                    tracker.addPosition(change.uptimeMillis, change.position)
                                    if (isDragging || longPressed) change.consume()
                                    break
                                }
                                if (longPressed) continue

                                val dx = change.position.x - down.position.x
                                val dy = change.position.y - down.position.y
                                if (!isDragging) {
                                    if (abs(dx) > slop && abs(dx) >= abs(dy)) {
                                        longPressJob.cancel()
                                        isDragging = true
                                        dragging = true
                                        val startPos = latestPosition().coerceIn(0f, last.toFloat())
                                        // Grab smoothly without a harsh snap if touched slightly off-center.
                                        anchorOffset = (startPos - xToPos(down.position.x)).coerceIn(-0.45f, 0.45f)
                                        currentDragPos = (xToPos(change.position.x) + anchorOffset).coerceIn(0f, last.toFloat())
                                        lastTickIndex = currentDragPos.roundToInt()
                                        latestScrubStart()
                                        latestScrub(currentDragPos)
                                        change.consume()
                                    } else if (abs(dy) > slop && abs(dy) > abs(dx)) {
                                        longPressJob.cancel()
                                        cancelled = true
                                        break
                                    }
                                } else {
                                    tracker.addPosition(change.uptimeMillis, change.position)
                                    val nextPos = (xToPos(change.position.x) + anchorOffset).coerceIn(0f, last.toFloat())
                                    dragVelocity = nextPos - currentDragPos
                                    currentDragPos = nextPos
                                    val slot = nextPos.roundToInt()
                                    if (slot != lastTickIndex) {
                                        lastTickIndex = slot
                                        haptics.tick()
                                    }
                                    latestScrub(nextPos)
                                    change.consume()
                                }
                            }
                        } finally {
                            longPressJob.cancel()
                            dragging = false
                            dragVelocity = 0f
                        }

                        if (isDragging) {
                            val vxSlots = tracker.calculateVelocity().x / slotWidth
                            val projected = (currentDragPos + vxSlots * 0.14f).roundToInt().coerceIn(0, last)
                            if (projected != lastTickIndex) haptics.tick()
                            latestScrubEnd(projected)
                        } else if (!longPressed && !cancelled) {
                            haptics.tick()
                            if (downIndex in latestTabs.indices) latestSelect(downIndex)
                        }
                    }
                },
        ) {
            // Sliding liquid indicator drawn on the full capsule so lifting while dragging never clips.
            val sheenColor = scheme.onSurface
            Box(
                Modifier
                    .fillMaxSize()
                    .drawBehind {
                        val count = tabs.size
                        if (count <= 0) return@drawBehind
                        val pad = BarPad.toPx()
                        val trackW = (size.width - pad * 2f).coerceAtLeast(1f)
                        val trackH = (size.height - pad * 2f).coerceAtLeast(1f)
                        val pos = position().coerceIn(0f, (count - 1).toFloat())
                        val slotW = trackW / count

                        // Organic elastic stretch mid-glide and while dragging quickly.
                        val frac = abs(pos - pos.roundToInt()) * 2f // 0 at rest, 1 midway between tabs
                        val speedStretch = (abs(dragVelocity) * 2.8f).coerceIn(0f, 1f)
                        val stretch = maxOf(frac * 0.15f, speedStretch * 0.18f) + dragLift * 0.06f

                        val pillW = (slotW * (1f + stretch)).coerceAtMost(trackW)
                        // Subtle vertical swell into the capsule's pad margin while dragging.
                        val extraH = pad * 1.1f * dragLift
                        val pillH = trackH + extraH
                        val centerX = pad + (pos + 0.5f) * slotW
                        val minLeft = pad - (pad * 0.5f * dragLift)
                        val maxLeft = (size.width - minLeft - pillW).coerceAtLeast(minLeft)
                        val left = (centerX - pillW * 0.5f).coerceIn(minLeft, maxLeft)
                        val top = (size.height - pillH) * 0.5f
                        val radius = CornerRadius(pillH * 0.5f, pillH * 0.5f)

                        // Clean tonal pill at rest; shifts to a clearer translucent glass lens while gliding/dragging.
                        val activeMotion = maxOf(dragLift, frac * 0.7f)
                        val fillAlpha = restPillFill.alpha * (1f - dragLift * 0.35f)
                        drawRoundRect(
                            color = restPillFill.copy(alpha = fillAlpha),
                            topLeft = Offset(left, top),
                            size = Size(pillW, pillH),
                            cornerRadius = radius,
                        )

                        // Soft top-edge glass reflection when moving or dragging.
                        val sheenAlpha = (dragLift * 0.12f + frac * 0.06f).coerceIn(0f, 0.16f)
                        if (sheenAlpha > 0.004f) {
                            drawRoundRect(
                                brush = Brush.verticalGradient(
                                    colors = listOf(sheenColor.copy(alpha = sheenAlpha), Color.Transparent),
                                    startY = top,
                                    endY = top + pillH * 0.75f,
                                ),
                                topLeft = Offset(left, top),
                                size = Size(pillW, pillH),
                                cornerRadius = radius,
                            )
                        }

                        // Subtle rim at rest; crisp illuminated glass border while gliding/dragging.
                        val rimColor = lerp(restPillRim, glassRim, activeMotion)
                        drawRoundRect(
                            color = rimColor,
                            topLeft = Offset(left, top),
                            size = Size(pillW, pillH),
                            cornerRadius = radius,
                            style = Stroke(width = (1.dp + (activeMotion * 0.35f).dp).toPx()),
                        )
                    },
            )

            // Equal-width tab slots over the sliding pill.
            Row(
                Modifier.fillMaxSize().padding(BarPad),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                tabs.forEachIndexed { index, feature ->
                    NavItem(
                        feature = feature,
                        index = index,
                        selected = index == latestSelected,
                        position = position,
                        activeTint = activeTint,
                        inactiveTint = inactiveTint,
                        onClick = {
                            haptics.tick()
                            onSelect(index)
                        },
                        onLongClick = {
                            haptics.longPress()
                            onEdit()
                        },
                        modifier = Modifier.weight(1f).fillMaxHeight(),
                    )
                }
            }
        }
    }
}

@Composable
private fun NavItem(
    feature: Feature,
    index: Int,
    selected: Boolean,
    position: () -> Float,
    activeTint: Color,
    inactiveTint: Color,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val proximity = (1f - abs(position() - index)).coerceIn(0f, 1f)
    val tint = lerp(inactiveTint, activeTint, proximity)
    val iconScale = 1f + 0.07f * proximity
    val filled = remember(feature.id, feature.icon) { navFilledIcon(feature.id, feature.icon) }

    Column(
        modifier
            .testTag("tab.${feature.id}")
            .semantics(mergeDescendants = true) {
                role = Role.Tab
                this.selected = selected
                contentDescription = feature.label
                onClick(label = feature.label) { onClick(); true }
                onLongClick(label = "Edit tabs") { onLongClick(); true }
            }
            .padding(horizontal = 2.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Box(
            Modifier
                .size(21.dp)
                .graphicsLayer {
                    scaleX = iconScale
                    scaleY = iconScale
                },
            contentAlignment = Alignment.Center,
        ) {
            if (proximity < 0.99f) {
                Icon(
                    feature.icon,
                    contentDescription = null,
                    modifier = Modifier.fillMaxSize().graphicsLayer { alpha = 1f - proximity },
                    tint = tint,
                )
            }
            if (proximity > 0.01f) {
                Icon(
                    filled,
                    contentDescription = null,
                    modifier = Modifier.fillMaxSize().graphicsLayer { alpha = proximity },
                    tint = tint,
                )
            }
        }
        Text(
            feature.label,
            style = MaterialTheme.typography.labelSmall.copy(fontSize = 10.5.sp, lineHeight = 12.sp, letterSpacing = 0.sp),
            fontWeight = if (proximity > 0.5f) FontWeight.SemiBold else FontWeight.Medium,
            color = tint,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
