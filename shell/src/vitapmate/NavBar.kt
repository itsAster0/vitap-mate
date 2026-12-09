package vitapmate

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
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
import androidx.compose.ui.unit.Velocity
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import vitapmate.ui.Feature
import vitapmate.ui.FloatingNavBar
import vitapmate.ui.FloatingNavBarPad
import vitapmate.ui.rememberHaptics

@Stable
class NavBarScrollState(private val scope: CoroutineScope) {
    var offset by mutableFloatStateOf(0f)
        private set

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

    val dragLift = animateFloatAsState(
        if (dragging) 1f else 0f,
        spring(dampingRatio = 0.85f, stiffness = 1600f),
        label = "nav.dragLift",
    )

    FloatingNavBar(
        tabs = tabs,
        position = position,
        modifier = modifier
            .graphicsLayer { translationY = scroll.offset }
            .testTag("nav.bar"),
        trackModifier = Modifier
            .onSizeChanged { trackWidthPx = it.width }
            .pointerInput(tabs.size) {
                val count = tabs.size
                val last = count - 1
                val slop = viewConfiguration.touchSlop * 0.65f
                val longPressMs = viewConfiguration.longPressTimeoutMillis

                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val padPx = FloatingNavBarPad.toPx()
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

                    var finished = false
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
                        finished = true
                    } finally {
                        longPressJob.cancel()
                        dragging = false
                        dragVelocity = 0f
                        // Ends the scrub even when the bar leaves mid-drag (a screen pushed, the tabs
                        // edited), else the shell keeps scrubbing; then it glides back to the open tab.
                        if (isDragging) {
                            val vxSlots = tracker.calculateVelocity().x / slotWidth
                            val projected = (currentDragPos + vxSlots * 0.14f).roundToInt().coerceIn(0, last)
                            if (finished && projected != lastTickIndex) haptics.tick()
                            latestScrubEnd(if (finished) projected else latestSelected)
                        }
                    }

                    if (!isDragging && !longPressed && !cancelled) {
                        haptics.tick()
                        if (downIndex in latestTabs.indices) latestSelect(downIndex)
                    }
                }
            },
        lift = { dragLift.value },
        dragVelocity = { dragVelocity },
        filledIcon = { navFilledIcon(it.id, it.icon) },
        itemModifier = { index, feature ->
            Modifier
                .testTag("tab.${feature.id}")
                .semantics(mergeDescendants = true) {
                    role = Role.Tab
                    selected = index == latestSelected
                    contentDescription = feature.label
                    onClick(label = feature.label) {
                        haptics.tick()
                        onSelect(index)
                        true
                    }
                    onLongClick(label = "Edit tabs") {
                        haptics.longPress()
                        onEdit()
                        true
                    }
                }
        },
    )
}
