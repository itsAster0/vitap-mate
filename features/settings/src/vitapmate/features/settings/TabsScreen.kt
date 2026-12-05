package vitapmate.features.settings

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import androidx.compose.ui.zIndex
import com.composables.icons.lucide.ArrowLeft
import com.composables.icons.lucide.ArrowRight
import com.composables.icons.lucide.CalendarClock
import com.composables.icons.lucide.CircleMinus
import com.composables.icons.lucide.GripVertical
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Plus
import com.composables.icons.lucide.RotateCcw
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.Trash2
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import vitapmate.core.SettingChange
import vitapmate.core.defaultSettings
import vitapmate.core.navTabsAdd
import vitapmate.core.navTabsMax
import vitapmate.core.navTabsMove
import vitapmate.core.navTabsRemove
import vitapmate.data.Settings
import vitapmate.observability.Log
import vitapmate.ui.AppTheme
import vitapmate.ui.Feature
import vitapmate.ui.MORE
import vitapmate.ui.Page
import vitapmate.ui.Pips
import vitapmate.ui.nums
import vitapmate.ui.rememberHaptics
import vitapmate.ui.showToast
import vitapmate.ui.tappable

private const val COLUMNS = 3

/** The LazyColumn index of the "Add to the bar" header, which an empty slot scrolls to. */
private const val ADD_HEADER_INDEX = 3

private fun ordinal(i: Int) = listOf("1st", "2nd", "3rd").getOrElse(i) { "${i + 1}th" }

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun TabsScreen() {
    val env = LocalSettingsEnv.current
    val saved = env.navTabs()
    val max = remember { navTabsMax().toInt() }
    val haptics = rememberHaptics()
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()
    val gapPx = with(LocalDensity.current) { ListItemDefaults.SegmentedGap.toPx() }

    // Settings.set lands with Rust's next push; until then the screen shows its own edit.
    var pending by remember { mutableStateOf<List<String>?>(null) }
    LaunchedEffect(saved) { pending = null }
    // The order while a row is held, saved once on release.
    var dragOrder by remember { mutableStateOf<List<String>?>(null) }
    var dragFrom by remember { mutableStateOf<List<String>>(emptyList()) }
    var lifted by remember { mutableStateOf<String?>(null) }
    var dragOffset by remember { mutableFloatStateOf(0f) }
    var settle by remember { mutableStateOf<Job?>(null) }
    val heights = remember { mutableMapOf<String, Int>() }

    val tabs = dragOrder ?: pending ?: saved
    val latestTabs by rememberUpdatedState(tabs)
    val full = tabs.size >= max
    val inBar = tabs.mapNotNull { env.featureById(it) }
    var activeId by remember { mutableStateOf(tabs.firstOrNull() ?: MORE) }
    val active = inBar.indexOfFirst { it.id == activeId }.coerceAtLeast(0)
    var selected by remember { mutableStateOf<String?>(null) }

    fun save(next: List<String>) {
        pending = next
        Settings.set(SettingChange.NavTabs(next))
        Log.info("ui.settings", "tabs ${next.joinToString(",")}")
    }

    fun undoable(next: List<String>, title: String, description: String, icon: ImageVector?) {
        val before = tabs
        save(next)
        showToast(title, description, "Undo" to { save(before) }, icon = icon)
    }

    fun move(id: String, to: Int) {
        val next = navTabsMove(tabs, id, to)
        if (next == tabs) return
        haptics.tick()
        save(next)
    }

    fun remove(id: String) {
        val next = navTabsRemove(tabs, id)
        if (next == tabs) return
        val f = env.featureById(id)
        haptics.tick()
        if (selected == id) selected = null
        if (activeId == id) activeId = next[tabs.indexOf(id).coerceAtMost(next.lastIndex)]
        undoable(next, "Removed ${f?.label ?: id}", "", f?.icon)
    }

    fun add(id: String) {
        val next = navTabsAdd(tabs, id)
        if (next == tabs) {
            haptics.reject()
            return
        }
        haptics.confirm()
        activeId = id
        save(next)
    }

    fun reset() {
        val next = defaultSettings().navTabs
        if (next == tabs) {
            haptics.reject()
            return
        }
        haptics.confirm()
        selected = null
        if (activeId !in next) activeId = next.first()
        undoable(next, "Tabs reset", next.mapNotNull { env.featureById(it)?.label }.joinToString(", "), Lucide.RotateCcw)
    }

    fun endDrag(id: String) {
        val order = dragOrder ?: return
        if (order != dragFrom) save(order)
        dragOrder = null
        settle = scope.launch {
            animate(dragOffset, 0f, animationSpec = tween(180, easing = FastOutSlowInEasing)) { v, _ -> dragOffset = v }
            if (lifted == id) lifted = null
        }
    }

    // Swaps the held row past a neighbour once it is dragged over half of it, keeping it under the finger.
    fun dragBy(id: String, dy: Float) {
        val order = dragOrder ?: return
        val i = order.indexOf(id)
        val above = order.getOrNull(i - 1)
        val below = order.getOrNull(i + 1)
        dragOffset += dy
        if (above == null) dragOffset = dragOffset.coerceAtLeast(0f)
        if (below == null) dragOffset = dragOffset.coerceAtMost(0f)
        if (below != null && dragOffset > (heights[below] ?: 0) / 2f) {
            dragOrder = navTabsMove(order, id, i + 1)
            dragOffset -= (heights[below] ?: 0) + gapPx
            haptics.tick()
        } else if (above != null && dragOffset < -(heights[above] ?: 0) / 2f) {
            dragOrder = navTabsMove(order, id, i - 1)
            dragOffset += (heights[above] ?: 0) + gapPx
            haptics.tick()
        }
    }

    Page("Tabs in the bar", "settings.tabs", actions = {
        TextButton({ reset() }, Modifier.testTag("settings.tabs.reset")) {
            Icon(Lucide.RotateCcw, null, Modifier.size(16.dp))
            Spacer(Modifier.width(6.dp))
            Text("Reset")
        }
    }) { padding ->
        val available = env.tabChoices.filter { it.id !in tabs && env.featureAvailable(it) }
        val smart = available.firstOrNull { it.id == env.messOrExamsId }
        val tiles = available - setOfNotNull(smart)
        LazyColumn(state = listState, contentPadding = padding) {
            item("preview") {
                BarStage(inBar, active) { i ->
                    haptics.tick()
                    activeId = inBar[i].id
                }
            }
            item("bar.header") {
                Row(Modifier.fillMaxWidth().padding(start = 32.dp, end = 32.dp, top = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("In the bar", Modifier.weight(1f).semantics { heading() }, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                    Pips(tabs.size, max, Modifier.width((max * 10).dp))
                    Spacer(Modifier.width(8.dp))
                    Text("${tabs.size} of $max", style = MaterialTheme.typography.labelMedium.nums(), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            item("bar.rows") {
                val slots = (max - tabs.size).coerceAtLeast(0)
                val count = tabs.size + slots
                Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                    tabs.forEachIndexed { i, id ->
                        val f = env.featureById(id) ?: return@forEachIndexed
                        key(id) {
                            TabRow(
                                feature = f,
                                index = i,
                                last = tabs.lastIndex,
                                shape = ListItemDefaults.segmentedShapes(i, count).shape,
                                current = id == activeId,
                                open = selected == id,
                                lifted = lifted == id,
                                offset = { if (lifted == id) dragOffset else 0f },
                                onToggle = {
                                    haptics.tick()
                                    selected = if (selected == id) null else id
                                    activeId = id
                                },
                                onMove = { to -> move(id, to) },
                                onRemove = { remove(id) },
                                onHeight = { heights[id] = it },
                                grip = Modifier.pointerInput(id) {
                                    detectDragGestures(
                                        onDragStart = {
                                            settle?.cancel()
                                            dragFrom = latestTabs
                                            dragOrder = latestTabs
                                            lifted = id
                                            dragOffset = 0f
                                            haptics.threshold()
                                        },
                                        onDragEnd = { endDrag(id) },
                                        onDragCancel = { endDrag(id) },
                                    ) { change, amount ->
                                        change.consume()
                                        dragBy(id, amount.y)
                                    }
                                },
                            )
                        }
                    }
                    repeat(slots) { s ->
                        EmptySlot(ListItemDefaults.segmentedShapes(tabs.size + s, count).shape) {
                            scope.launch { listState.animateScrollToItem(ADD_HEADER_INDEX) }
                        }
                    }
                }
                Text(
                    "More always stays: it holds everything else. Long-press the bar anywhere to come back here.",
                    Modifier.padding(start = 32.dp, top = 8.dp, end = 32.dp),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            item("add.header") {
                Row(Modifier.fillMaxWidth().padding(start = 32.dp, end = 32.dp, top = 24.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text("Add to the bar", Modifier.weight(1f).semantics { heading() }, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                    Text(if (available.isEmpty()) "All in the bar" else "${available.size} available", style = MaterialTheme.typography.labelMedium.nums(), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (full && available.isNotEmpty()) item("add.full") { FullBanner(Modifier.animateItem()) }
            smart?.let { f ->
                item("add.smart") {
                    SmartCard(f, env.featureById("exams")?.icon ?: Lucide.CalendarClock, !full, Modifier.animateItem()) { add(f.id) }
                }
            }
            if (tiles.isNotEmpty()) {
                item("add.tiles") {
                    Column(
                        Modifier.animateItem().padding(horizontal = 16.dp, vertical = 8.dp).clip(MaterialTheme.shapes.extraLarge),
                        verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap),
                    ) {
                        tiles.chunked(COLUMNS).forEach { row ->
                            Row(horizontalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                                row.forEach { f -> AddTile(f, !full, Modifier.weight(1f)) { add(f.id) } }
                                repeat(COLUMNS - row.size) { Spacer(Modifier.weight(1f)) }
                            }
                        }
                    }
                }
            }
            item("end") { Spacer(Modifier.height(16.dp)) }
        }
    }
}

/**
 * One tab in the bar: a grip to drag, a tap for Left / Right / Remove, and the same three as
 * TalkBack actions so nothing needs the gesture.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun TabRow(
    feature: Feature,
    index: Int,
    last: Int,
    shape: Shape,
    current: Boolean,
    open: Boolean,
    lifted: Boolean,
    offset: () -> Float,
    onToggle: () -> Unit,
    onMove: (Int) -> Unit,
    onRemove: () -> Unit,
    onHeight: (Int) -> Unit,
    grip: Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val id = feature.id
    val locked = id == MORE
    val lift by animateFloatAsState(if (lifted) 1f else 0f, MaterialTheme.motionScheme.fastSpatialSpec<Float>(), label = "tabs.row.lift")
    val liftShape = RoundedCornerShape(20.dp)
    Column(
        Modifier.fillMaxWidth()
            .zIndex(if (lifted) 1f else 0f)
            .slideOnReorder(index, enabled = !lifted)
            .graphicsLayer {
                translationY = offset()
                shadowElevation = 10.dp.toPx() * lift
                this.shape = if (lifted) liftShape else shape
                clip = true
            }
            .background(if (lifted) scheme.surfaceContainerHigh else if (open) scheme.surfaceContainer else AppTheme.colors.card)
            .onSizeChanged { onHeight(it.height) }
            .semantics {
                customActions = listOfNotNull(
                    if (index > 0) CustomAccessibilityAction("Move ${feature.label} left") { onMove(index - 1); true } else null,
                    if (index < last) CustomAccessibilityAction("Move ${feature.label} right") { onMove(index + 1); true } else null,
                    if (!locked) CustomAccessibilityAction("Remove ${feature.label}") { onRemove(); true } else null,
                )
            }
            .testTag("settings.tab.$id"),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 64.dp).clickable(onClickLabel = if (open) "Hide moves" else "Show moves", onClick = onToggle)
                .padding(start = 2.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                grip.size(40.dp, 48.dp).semantics { contentDescription = "Reorder ${feature.label}. Drag, or tap the row for Left and Right" }
                    .testTag("settings.tab.$id.grip"),
                Alignment.Center,
            ) { Icon(Lucide.GripVertical, null, Modifier.size(18.dp), tint = if (lifted) scheme.onSurface else scheme.onSurfaceVariant) }
            Box(
                Modifier.size(40.dp).background(if (current) tones.accentTone.subtle else scheme.secondaryContainer, RoundedCornerShape(14.dp)),
                Alignment.Center,
            ) { Icon(feature.icon, null, Modifier.size(20.dp), tint = if (current) tones.accentTone.onSubtle else scheme.onSecondaryContainer) }
            Column(Modifier.weight(1f).padding(start = 12.dp)) {
                Text(feature.label, style = MaterialTheme.typography.bodyLarge, color = scheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    if (locked) "${ordinal(index)} · always stays" else "${ordinal(index)} in the bar",
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                )
            }
            if (locked) {
                IconButton({}, Modifier.testTag("settings.tab.$id.locked"), enabled = false) { Icon(Lucide.Lock, "More can't be removed", Modifier.size(20.dp)) }
            } else {
                IconButton(
                    onRemove,
                    Modifier.testTag("settings.tab.$id.remove"),
                    colors = IconButtonDefaults.iconButtonColors(contentColor = tones.danger.base),
                ) { Icon(Lucide.CircleMinus, "Remove ${feature.label}") }
            }
        }
        AnimatedVisibility(open && !lifted, enter = expandVertically() + fadeIn(), exit = shrinkVertically() + fadeOut()) {
            Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, bottom = 12.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                val pad = PaddingValues(horizontal = 8.dp)
                FilledTonalButton(
                    { onMove(index - 1) },
                    Modifier.weight(1f).height(40.dp).testTag("settings.tab.$id.up"),
                    enabled = index > 0,
                    shape = RoundedCornerShape(topStart = 20.dp, bottomStart = 20.dp, topEnd = 6.dp, bottomEnd = 6.dp),
                    contentPadding = pad,
                ) {
                    Icon(Lucide.ArrowLeft, null, Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Left", maxLines = 1)
                }
                FilledTonalButton(
                    { onMove(index + 1) },
                    Modifier.weight(1f).height(40.dp).testTag("settings.tab.$id.down"),
                    enabled = index < last,
                    shape = if (locked) RoundedCornerShape(topStart = 6.dp, bottomStart = 6.dp, topEnd = 20.dp, bottomEnd = 20.dp) else RoundedCornerShape(6.dp),
                    contentPadding = pad,
                ) {
                    Text("Right", maxLines = 1)
                    Spacer(Modifier.width(6.dp))
                    Icon(Lucide.ArrowRight, null, Modifier.size(16.dp))
                }
                if (!locked) {
                    FilledTonalButton(
                        onRemove,
                        Modifier.weight(1f).height(40.dp).testTag("settings.tab.$id.remove.inline"),
                        shape = RoundedCornerShape(topStart = 6.dp, bottomStart = 6.dp, topEnd = 20.dp, bottomEnd = 20.dp),
                        colors = ButtonDefaults.filledTonalButtonColors(containerColor = tones.danger.subtle, contentColor = tones.danger.onSubtle),
                        contentPadding = pad,
                    ) {
                        Icon(Lucide.Trash2, null, Modifier.size(15.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Remove", maxLines = 1)
                    }
                }
            }
        }
    }
}

/** Slides a row from where it was when its [index] changes, so neighbours glide instead of jumping. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Modifier.slideOnReorder(index: Int, enabled: Boolean): Modifier {
    val scope = rememberCoroutineScope()
    val shift = remember { Animatable(0f) }
    val spec = MaterialTheme.motionScheme.defaultSpatialSpec<Float>()
    // [y, index] at the last placement; plain floats, as a placement must not recompose.
    val last = remember { floatArrayOf(Float.NaN, -1f) }
    return onPlaced { coords ->
        val y = coords.positionInParent().y
        val from = last[0]
        val moved = !from.isNaN() && last[1].toInt() != index && y != from
        last[0] = y
        last[1] = index.toFloat()
        if (moved && enabled) {
            scope.launch {
                shift.snapTo(shift.value + from - y)
                shift.animateTo(0f, spec)
            }
        }
    }.graphicsLayer { translationY = shift.value }
}

@Composable
private fun EmptySlot(shape: Shape, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val dash = scheme.outlineVariant
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .drawBehind {
                val width = 1.5.dp.toPx()
                drawOutline(
                    shape.createOutline(size, layoutDirection, this),
                    dash,
                    style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx()))),
                )
            }
            .clip(shape).clickable(onClickLabel = "Go to tabs to add", onClick = onClick)
            .padding(start = 54.dp, end = 16.dp)
            .testTag("settings.tabs.empty"),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Lucide.Plus, null, Modifier.size(16.dp), tint = scheme.onSurfaceVariant)
        Text("Empty slot · add a tab below", style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
    }
}

@Composable
private fun FullBanner(modifier: Modifier = Modifier) {
    val tone = AppTheme.tones.warning
    Row(
        modifier.padding(horizontal = 16.dp, vertical = 4.dp).fillMaxWidth().background(tone.subtle, RoundedCornerShape(16.dp))
            .padding(horizontal = 12.dp, vertical = 10.dp).testTag("settings.tabs.full"),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Lucide.Info, null, Modifier.size(16.dp), tint = tone.onSubtle)
        Text("The bar is full. Remove a tab to add another.", style = MaterialTheme.typography.bodySmall, color = tone.onSubtle)
    }
}

/** Mess or exams, which switches itself, gets a card that shows the switch rather than a supporting line. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun SmartCard(feature: Feature, examsIcon: ImageVector, enabled: Boolean, modifier: Modifier = Modifier, onAdd: () -> Unit) {
    val tones = AppTheme.tones
    val tone = tones.accentTone
    Row(
        modifier.padding(horizontal = 16.dp, vertical = 4.dp).fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(tone.subtle)
            .testTag("settings.add.${feature.id}").padding(14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SwapGlyph(feature.icon, examsIcon)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(feature.label, style = MaterialTheme.typography.titleMedium, color = tone.onSubtle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(
                    Modifier.height(18.dp).background(tone.base, CircleShape).padding(horizontal = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(3.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Lucide.Sparkles, null, Modifier.size(10.dp), tint = tone.subtle)
                    Text("SMART", style = MaterialTheme.typography.labelSmall.copy(fontSize = 10.sp, fontWeight = FontWeight.ExtraBold, letterSpacing = 0.4.sp), color = tone.subtle)
                }
            }
            Text(
                "Shows Exams from 1 hour before a paper, and your mess menu the rest of the time.",
                style = MaterialTheme.typography.bodySmall,
                color = tone.onSubtle.copy(alpha = 0.85f),
            )
        }
        FilledIconButton(
            onClick = onAdd,
            shapes = IconButtonDefaults.shapes(),
            modifier = Modifier.testTag("settings.add.${feature.id}.add"),
            enabled = enabled,
            colors = IconButtonDefaults.filledIconButtonColors(containerColor = tones.accent, contentColor = tones.onAccent),
        ) { Icon(Lucide.Plus, "Add ${feature.label}") }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun SwapGlyph(mess: ImageVector, exams: ImageVector) {
    val tone = AppTheme.tones.accentTone
    val cookie = MaterialShapes.Cookie9Sided.toShape()
    val mix by rememberInfiniteTransition(label = "tabs.smart").animateFloat(
        0f,
        1f,
        infiniteRepeatable(tween(2000, delayMillis = 1600, easing = FastOutSlowInEasing), RepeatMode.Reverse),
        label = "tabs.smart.mix",
    )
    Box(Modifier.size(44.dp), Alignment.Center) {
        Box(Modifier.fillMaxSize().graphicsLayer { rotationZ = 40f * mix }.background(tone.base.copy(alpha = 0.18f), cookie))
        Icon(
            mess,
            null,
            Modifier.size(20.dp).graphicsLayer {
                alpha = 1f - mix
                scaleX = 1f - 0.3f * mix
                scaleY = scaleX
                rotationZ = -20f * mix
            },
            tint = tone.base,
        )
        Icon(
            exams,
            null,
            Modifier.size(20.dp).graphicsLayer {
                alpha = mix
                scaleX = 0.7f + 0.3f * mix
                scaleY = scaleX
                rotationZ = 20f * (1f - mix)
            },
            tint = tone.base,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AddTile(feature: Feature, enabled: Boolean, modifier: Modifier = Modifier, onAdd: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val cookie = MaterialShapes.Cookie7Sided.toShape()
    Box(modifier.testTag("settings.add.${feature.id}")) {
        Box(
            Modifier.fillMaxWidth().graphicsLayer { alpha = if (enabled) 1f else 0.4f }
                .clip(ListItemDefaults.segmentedShapes(1, 3).shape).background(AppTheme.colors.card)
                .tappable(if (enabled) onAdd else null, "Add ${feature.label}", Role.Button)
                .testTag("settings.add.${feature.id}.add"),
        ) {
            Column(Modifier.fillMaxWidth().padding(start = 4.dp, top = 16.dp, end = 4.dp, bottom = 12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.size(46.dp).background(scheme.secondaryContainer, cookie), Alignment.Center) {
                    Icon(feature.icon, null, Modifier.size(22.dp), tint = scheme.onSecondaryContainer)
                }
                Text(
                    feature.label,
                    Modifier.fillMaxWidth().padding(top = 8.dp),
                    style = MaterialTheme.typography.labelLarge,
                    color = scheme.onSurface,
                    textAlign = TextAlign.Center,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Box(
                Modifier.align(Alignment.TopEnd).padding(top = 8.dp, end = 8.dp).size(20.dp).background(tones.accentTone.subtle, CircleShape),
                Alignment.Center,
            ) { Icon(Lucide.Plus, null, Modifier.size(12.dp), tint = tones.accentTone.onSubtle) }
        }
    }
}

@Composable
fun BarPreview(modifier: Modifier = Modifier, iconSize: Dp = 15.dp, gap: Dp = 12.dp) {
    val env = LocalSettingsEnv.current
    Row(
        modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh, RoundedCornerShape(iconSize - 1.dp)).padding(horizontal = iconSize * 2 / 3, vertical = iconSize / 3),
        horizontalArrangement = Arrangement.spacedBy(gap),
    ) {
        env.navTabs().forEach { id -> env.featureById(id)?.let { Icon(it.icon, null, Modifier.size(iconSize), tint = MaterialTheme.colorScheme.onSurface) } }
    }
}
