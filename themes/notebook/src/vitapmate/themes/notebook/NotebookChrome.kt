package vitapmate.themes.notebook

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.interaction.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.ArrowRight
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.ui.AppTheme
import vitapmate.ui.ButtonSize
import vitapmate.ui.rememberHaptics
import vitapmate.ui.system.ActionPhase
import vitapmate.ui.system.ButtonKind
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.system.LocalDesign
import kotlin.math.roundToInt

private const val DISABLED_ALPHA = 0.42f

/** Animated 0..1 press depth so controls sink into the page while held. */
@Composable
private fun rememberPressDepth(interaction: MutableInteractionSource): State<Float> {
    val pressed by interaction.collectIsPressedAsState()
    return animateFloatAsState(
        targetValue = if (pressed) 1f else 0f,
        animationSpec = tween(if (pressed) 60 else 160),
        label = "notebook.press",
    )
}

/**
 * Draws the sheet edge peeking out 2dp below-right and slides the control 1.5dp into it while
 * pressed. [depth] is read in the layer and draw phases only, so pressing never recomposes.
 */
private fun Modifier.paperPress(shape: Shape, edge: Color, depth: () -> Float): Modifier = this
    .drawWithCache {
        val outline = shape.createOutline(size, layoutDirection, this)
        val offset = 2.dp.toPx()
        onDrawBehind {
            if (edge.alpha > 0.01f) translate(offset, offset) { drawOutline(outline, edge) }
        }
    }
    .graphicsLayer {
        val shift = depth() * 1.5.dp.toPx()
        translationX = shift
        translationY = shift
    }

/** Marker swipe across the lower part of a control, scaled by [amount]. */
private fun DrawScope.markerWash(color: Color, amount: Float) {
    if (amount <= 0.01f) return
    val top = size.height * 0.5f
    drawRect(color.copy(alpha = color.alpha * amount), Offset(0f, top), Size(size.width, size.height - top))
}

@Composable
private fun controlShape(): Shape = RoundedCornerShape(LocalDesign.current.shapes.cornerRadius(10.dp))

@Composable
internal fun InkButtonImpl(
    onPress: (() -> Unit)?,
    modifier: Modifier,
    kind: ButtonKind,
    size: ButtonSize,
    prefix: ImageVector?,
    content: @Composable RowScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val shape = controlShape()
    val enabled = onPress != null
    val interaction = remember { MutableInteractionSource() }
    val depth = rememberPressDepth(interaction)
    val danger = if (dark) scheme.error else MarginRed

    val fill = when (kind) {
        ButtonKind.Primary -> scheme.primary
        ButtonKind.Tonal -> scheme.primaryContainer
        ButtonKind.Outline -> paperColor(scheme, dark)
        ButtonKind.Ghost -> Color.Transparent
        ButtonKind.Danger -> danger
    }
    val contentColor = when (kind) {
        ButtonKind.Primary -> scheme.onPrimary
        ButtonKind.Tonal -> scheme.onPrimaryContainer
        ButtonKind.Outline, ButtonKind.Ghost -> scheme.primary
        ButtonKind.Danger -> if (dark) scheme.onError else Color.White
    }
    val deepen = if (dark) Color.White else Color.Black
    val border = when (kind) {
        ButtonKind.Primary -> lerp(scheme.primary, deepen, 0.3f)
        ButtonKind.Danger -> lerp(danger, deepen, 0.3f)
        ButtonKind.Tonal, ButtonKind.Outline -> inkLine(scheme, dark, ink)
        ButtonKind.Ghost -> Color.Transparent
    }
    val edgeWidth = if (kind == ButtonKind.Ghost) 0.dp else inkWidth(design, 1.2f)
    val sheet = when {
        kind == ButtonKind.Ghost -> Color.Transparent
        dark -> Color.Black.copy(alpha = 0.45f)
        else -> border.copy(alpha = 0.32f)
    }
    val wash = highlighterColor(dark).copy(alpha = (if (dark) 0.22f else 0.4f) * highlight)
    val washes = kind == ButtonKind.Ghost || kind == ButtonKind.Outline || kind == ButtonKind.Tonal

    Box(
        modifier = modifier
            .defaultMinSize(minHeight = size.min)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .paperPress(shape, sheet) { depth.value }
            .clip(shape)
            .background(fill, shape)
            .drawBehind { if (washes) markerWash(wash, depth.value) }
            .then(if (edgeWidth > 0.dp) Modifier.border(edgeWidth, border, shape) else Modifier)
            .clickable(
                interactionSource = interaction,
                indication = LocalIndication.current,
                enabled = enabled,
                role = Role.Button,
                onClick = { onPress?.invoke() },
            )
            .padding(size.padding),
        contentAlignment = Alignment.Center,
    ) {
        CompositionLocalProvider(LocalContentColor provides contentColor) {
            ProvideTextStyle(MaterialTheme.typography.labelLarge) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(size.gap, Alignment.CenterHorizontally),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    prefix?.let { Icon(it, contentDescription = null, modifier = Modifier.size(18.dp)) }
                    content()
                }
            }
        }
    }
}

@Composable
internal fun InkActionButtonImpl(
    phase: ActionPhase,
    onPress: (() -> Unit)?,
    modifier: Modifier,
    size: ButtonSize,
    idleLabel: String,
    busyLabel: String,
    doneLabel: String,
    icon: ImageVector?,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val shape = controlShape()
    val interaction = remember { MutableInteractionSource() }
    val depth = rememberPressDepth(interaction)
    val enabled = phase == ActionPhase.Idle && onPress != null
    val label = when (phase) {
        ActionPhase.Idle -> idleLabel
        ActionPhase.Busy -> busyLabel
        ActionPhase.Done -> doneLabel
    }
    val fill by animateColorAsState(
        targetValue = when (phase) {
            ActionPhase.Idle -> scheme.primary
            ActionPhase.Busy -> lerp(scheme.primary, scheme.surface, 0.18f)
            ActionPhase.Done -> tones.success.base
        },
        label = "notebook.action.fill",
    )
    val contentColor by animateColorAsState(
        targetValue = if (phase == ActionPhase.Done) (if (dark) scheme.surface else Color.White) else scheme.onPrimary,
        label = "notebook.action.content",
    )
    val border = lerp(fill, if (dark) Color.White else Color.Black, 0.3f)
    val sheet = if (dark) Color.Black.copy(alpha = 0.45f) else border.copy(alpha = 0.32f)
    val wash = highlighterColor(dark).copy(alpha = (if (dark) 0.3f else 0.45f) * highlight)

    Box(
        modifier = modifier
            .defaultMinSize(minHeight = size.min)
            .alpha(if (phase == ActionPhase.Idle && onPress == null) DISABLED_ALPHA else 1f)
            .paperPress(shape, sheet) { depth.value }
            .clip(shape)
            .background(fill, shape)
            .drawBehind {
                if (phase == ActionPhase.Done) {
                    // A confident highlighter underline once VTOP has confirmed the action.
                    val h = 3.dp.toPx()
                    drawRect(
                        wash,
                        Offset(this.size.width * 0.18f, this.size.height - h * 2.2f),
                        Size(this.size.width * 0.64f, h),
                    )
                }
            }
            .then(inkWidth(design, 1.2f).let { w -> if (w > 0.dp) Modifier.border(w, border, shape) else Modifier })
            .clickable(
                interactionSource = interaction,
                indication = LocalIndication.current,
                enabled = enabled,
                role = Role.Button,
                onClick = { onPress?.invoke() },
            )
            .padding(size.padding),
        contentAlignment = Alignment.Center,
    ) {
        CompositionLocalProvider(LocalContentColor provides contentColor) {
            ProvideTextStyle(MaterialTheme.typography.labelLarge) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(size.gap, Alignment.CenterHorizontally),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    when (phase) {
                        ActionPhase.Busy -> CircularProgressIndicator(
                            modifier = Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                            color = contentColor,
                        )
                        ActionPhase.Done -> Icon(Lucide.Check, contentDescription = null, modifier = Modifier.size(18.dp))
                        ActionPhase.Idle -> icon?.let { Icon(it, contentDescription = null, modifier = Modifier.size(18.dp)) }
                    }
                    Text(label, maxLines = 1)
                }
            }
        }
    }
}

@Composable
internal fun InkIconActionImpl(
    onPress: (() -> Unit)?,
    label: String,
    modifier: Modifier,
    kind: IconActionKind,
    content: @Composable () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val shape = RoundedCornerShape(design.shapes.cornerRadius(12.dp))
    val enabled = onPress != null
    val interaction = remember { MutableInteractionSource() }
    val depth = rememberPressDepth(interaction)

    val fill = when (kind) {
        IconActionKind.Plain -> Color.Transparent
        IconActionKind.Tonal -> scheme.primaryContainer
        IconActionKind.Outline -> paperColor(scheme, dark)
        IconActionKind.Filled -> scheme.primary
    }
    val tint = when (kind) {
        IconActionKind.Plain -> scheme.onSurfaceVariant
        IconActionKind.Tonal -> scheme.onPrimaryContainer
        IconActionKind.Outline -> scheme.primary
        IconActionKind.Filled -> scheme.onPrimary
    }
    val border = when (kind) {
        IconActionKind.Plain -> Color.Transparent
        IconActionKind.Filled -> lerp(scheme.primary, if (dark) Color.White else Color.Black, 0.3f)
        else -> inkLine(scheme, dark, ink)
    }
    val edgeWidth = if (kind == IconActionKind.Plain) 0.dp else inkWidth(design, 1.1f)
    val sheet = when {
        kind == IconActionKind.Plain -> Color.Transparent
        dark -> Color.Black.copy(alpha = 0.42f)
        else -> border.copy(alpha = 0.3f)
    }
    val wash = highlighterColor(dark).copy(alpha = (if (dark) 0.26f else 0.45f) * highlight)

    Box(
        modifier = modifier
            .size(44.dp)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .paperPress(shape, sheet) { depth.value }
            .clip(shape)
            .background(fill, shape)
            .drawBehind {
                if (kind != IconActionKind.Filled) {
                    val p = depth.value
                    if (p > 0.01f) drawCircle(wash.copy(alpha = wash.alpha * p), size.minDimension * 0.42f)
                }
            }
            .then(if (edgeWidth > 0.dp) Modifier.border(edgeWidth, border, shape) else Modifier)
            .clickable(
                interactionSource = interaction,
                indication = LocalIndication.current,
                enabled = enabled,
                role = Role.Button,
                onClick = { onPress?.invoke() },
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        CompositionLocalProvider(LocalContentColor provides tint) { content() }
    }
}

@Composable
internal fun InkChoiceChipImpl(
    selected: Boolean,
    onClick: () -> Unit,
    label: String,
    modifier: Modifier,
    icon: ImageVector?,
    enabled: Boolean,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val shape = RoundedCornerShape(design.shapes.cornerRadius(6.dp))
    val interaction = remember { MutableInteractionSource() }
    val depth = rememberPressDepth(interaction)
    val paper = paperColor(scheme, dark)
    val washed = lerp(paper, highlighterColor(dark), (if (dark) 0.24f else 0.4f) * (0.4f + 0.6f * highlight))

    val bg by animateColorAsState(if (selected) washed else paper, label = "notebook.chip.bg")
    val fg by animateColorAsState(if (selected) scheme.onSurface else scheme.onSurfaceVariant, label = "notebook.chip.fg")
    val border by animateColorAsState(
        targetValue = if (selected) scheme.primary else inkLine(scheme, dark, ink * 0.5f).copy(alpha = 0.7f),
        label = "notebook.chip.border",
    )
    val edgeWidth = inkWidth(design, if (selected) 1.4f else 0.9f)
    val sheet = if (selected) (if (dark) Color.Black.copy(alpha = 0.4f) else scheme.primary.copy(alpha = 0.22f)) else Color.Transparent

    Box(
        modifier = modifier
            .defaultMinSize(minHeight = 36.dp)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .paperPress(shape, sheet) { depth.value }
            .clip(shape)
            .background(bg, shape)
            .then(if (edgeWidth > 0.dp) Modifier.border(edgeWidth, border, shape) else Modifier)
            .clickable(
                interactionSource = interaction,
                indication = LocalIndication.current,
                enabled = enabled,
                role = Role.Checkbox,
                onClick = onClick,
            )
            .semantics { this.selected = selected }
            .padding(horizontal = 12.dp, vertical = 7.dp),
        contentAlignment = Alignment.Center,
    ) {
        CompositionLocalProvider(LocalContentColor provides fg) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                when {
                    icon != null -> Icon(icon, null, Modifier.size(16.dp), tint = if (selected) scheme.primary else fg)
                    selected -> Icon(Lucide.Check, null, Modifier.size(14.dp), tint = scheme.primary)
                }
                Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 1)
            }
        }
    }
}

@Composable
internal fun InkSwitchImpl(
    checked: Boolean,
    onCheckedChange: ((Boolean) -> Unit)?,
    modifier: Modifier,
    enabled: Boolean,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val trackShape = RoundedCornerShape(design.shapes.cornerRadius(10.dp))
    val thumbShape = RoundedCornerShape(design.shapes.cornerRadius(6.dp))
    val position by animateFloatAsState(
        targetValue = if (checked) 1f else 0f,
        animationSpec = spring(dampingRatio = 0.82f, stiffness = 620f),
        label = "notebook.switch.pos",
    )
    val track by animateColorAsState(if (checked) scheme.primary else paperColor(scheme, dark), label = "notebook.switch.track")
    val inkEdge = inkLine(scheme, dark, ink)
    val trackEdge = if (checked) lerp(scheme.primary, if (dark) Color.White else Color.Black, 0.3f) else inkEdge
    val wash = highlighterColor(dark).copy(alpha = (if (dark) 0.3f else 0.5f) * highlight)
    val density = LocalDensity.current
    val trackW = 52.dp
    val thumb = 22.dp
    val pad = 4.dp
    val travelPx = with(density) { (trackW - thumb - pad * 2).toPx() }

    val toggle = if (onCheckedChange != null) {
        Modifier.toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onCheckedChange)
    } else {
        Modifier
    }

    Box(
        modifier = modifier
            .width(trackW)
            .height(30.dp)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .clip(trackShape)
            .background(track, trackShape)
            .drawBehind {
                // Ruled line through the empty slot, like the track was drawn on the page.
                if (position < 0.99f) {
                    val y = size.height / 2f
                    drawLine(ruleColor(dark).copy(alpha = (if (dark) 0.18f else 0.45f) * (1f - position)), Offset(10.dp.toPx(), y), Offset(size.width - 10.dp.toPx(), y), 1.dp.toPx())
                }
            }
            .border(inkWidth(design, 1.2f).coerceAtLeast(0.6.dp), trackEdge, trackShape)
            .then(toggle)
            .padding(pad),
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(
            modifier = Modifier
                .offset { IntOffset((position * travelPx).roundToInt(), 0) }
                .size(thumb)
                .clip(thumbShape)
                .background(if (dark) ChalkCream else PaperWhite, thumbShape)
                .drawBehind { if (checked) markerWash(wash, 1f) }
                .border(1.2.dp, if (checked) trackEdge else inkEdge, thumbShape),
            contentAlignment = Alignment.Center,
        ) {
            if (checked) Icon(Lucide.Check, null, Modifier.size(13.dp), tint = if (dark) Chalkboard else InkNavy)
        }
    }
}

@Composable
internal fun RulerSliderImpl(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier,
    valueRange: ClosedFloatingPointRange<Float>,
    enabled: Boolean,
    onValueChangeFinished: (() -> Unit)?,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val span = (valueRange.endInclusive - valueRange.start).takeIf { it > 0f } ?: 1f
    val safeEnd = valueRange.endInclusive.coerceAtLeast(valueRange.start)
    val clamped = value.coerceIn(valueRange.start, safeEnd)
    val fraction = ((clamped - valueRange.start) / span).coerceIn(0f, 1f)

    val latestOnChange by rememberUpdatedState(onValueChange)
    val latestOnFinished by rememberUpdatedState(onValueChangeFinished)
    val latestRange by rememberUpdatedState(valueRange)
    val thumbRadiusPx = with(LocalDensity.current) { 10.dp.toPx() }
    var widthPx by remember { mutableFloatStateOf(1f) }

    fun valueForX(x: Float): Float {
        val usable = (widthPx - thumbRadiusPx * 2f).coerceAtLeast(1f)
        val f = ((x - thumbRadiusPx) / usable).coerceIn(0f, 1f)
        return latestRange.start + f * (latestRange.endInclusive - latestRange.start)
    }

    val inkColor = inkLine(scheme, dark, ink)
    val marker = highlighterColor(dark).copy(alpha = (if (dark) 0.42f else 0.6f) * (0.35f + 0.65f * highlight))
    val active = scheme.primary
    val paper = if (dark) ChalkCream else PaperWhite

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(36.dp)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .onSizeChanged { widthPx = it.width.toFloat().coerceAtLeast(1f) }
            .semantics {
                progressBarRangeInfo = ProgressBarRangeInfo(clamped, valueRange.start..safeEnd)
                if (enabled) {
                    setProgress { target ->
                        latestOnChange(target.coerceIn(valueRange.start, safeEnd))
                        latestOnFinished?.invoke()
                        true
                    }
                }
            }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                detectTapGestures { offset ->
                    latestOnChange(valueForX(offset.x))
                    latestOnFinished?.invoke()
                }
            }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                detectHorizontalDragGestures(
                    onDragEnd = { latestOnFinished?.invoke() },
                    onDragCancel = { latestOnFinished?.invoke() },
                ) { change, _ ->
                    change.consume()
                    latestOnChange(valueForX(change.position.x))
                }
            },
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val cy = size.height / 2f
            val startX = thumbRadiusPx
            val endX = (size.width - thumbRadiusPx).coerceAtLeast(startX)
            val thumbX = startX + (endX - startX) * fraction
            val hair = 1.2.dp.toPx()

            // Ruler: a thin ink line with ticks every tenth, longer at the ends and middle.
            drawLine(inkColor.copy(alpha = 0.7f), Offset(startX, cy), Offset(endX, cy), hair, StrokeCap.Round)
            for (i in 0..10) {
                val x = startX + (endX - startX) * i / 10f
                val tall = if (i % 5 == 0) 5.dp.toPx() else 2.6.dp.toPx()
                drawLine(inkColor.copy(alpha = 0.55f), Offset(x, cy - tall), Offset(x, cy), hair * 0.8f, StrokeCap.Round)
            }
            if (thumbX > startX) {
                // Translucent marker swipe over the chosen part of the ruler, then the inked stroke.
                drawLine(marker, Offset(startX, cy + 1.dp.toPx()), Offset(thumbX, cy + 1.dp.toPx()), 9.dp.toPx(), StrokeCap.Butt)
                drawLine(active, Offset(startX, cy), Offset(thumbX, cy), 2.4.dp.toPx(), StrokeCap.Round)
            }
            drawCircle(Color.Black.copy(alpha = if (dark) 0.35f else 0.12f), thumbRadiusPx * 0.95f, Offset(thumbX + 1.5.dp.toPx(), cy + 1.5.dp.toPx()))
            drawCircle(paper, thumbRadiusPx * 0.95f, Offset(thumbX, cy))
            drawCircle(active, thumbRadiusPx * 0.95f, Offset(thumbX, cy), style = Stroke(width = 2.dp.toPx()))
            drawCircle(active, thumbRadiusPx * 0.3f, Offset(thumbX, cy))
        }
    }
}

@Composable
internal fun InkSlideToConfirmImpl(
    label: String,
    confirmedLabel: String,
    confirmed: Boolean,
    onConfirm: () -> Unit,
    modifier: Modifier,
    enabled: Boolean,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val shape = RoundedCornerShape(design.shapes.cornerRadius(12.dp))
    val thumbShape = RoundedCornerShape(design.shapes.cornerRadius(9.dp))
    val latestOnConfirm by rememberUpdatedState(onConfirm)
    val haptics = rememberHaptics()
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val progress = remember { Animatable(if (confirmed) 1f else 0f) }
    var travelPx by remember { mutableFloatStateOf(1f) }
    val thumbPx = with(density) { 44.dp.toPx() }
    val padPx = with(density) { 4.dp.toPx() }

    LaunchedEffect(confirmed) {
        progress.animateTo(if (confirmed) 1f else 0f, spring(dampingRatio = 0.85f, stiffness = 700f))
    }

    val track by animateColorAsState(if (confirmed) tones.success.subtle else paperColor(scheme, dark), label = "notebook.slide.track")
    val thumbFill by animateColorAsState(if (confirmed) tones.success.base else scheme.primary, label = "notebook.slide.thumb")
    val edge = inkLine(scheme, dark, ink)
    val marker = highlighterColor(dark).copy(alpha = (if (dark) 0.26f else 0.42f) * (0.35f + 0.65f * highlight))
    val rule = ruleColor(dark).copy(alpha = if (dark) 0.12f else 0.35f)

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(52.dp)
            .alpha(if (enabled || confirmed) 1f else DISABLED_ALPHA)
            .clip(shape)
            .background(track, shape)
            .drawBehind {
                val y = size.height - 12.dp.toPx()
                drawLine(rule, Offset(thumbPx + padPx * 3f, y), Offset(size.width - 16.dp.toPx(), y), 1.dp.toPx())
                val p = progress.value.coerceIn(0f, 1f)
                if (p > 0.01f && !confirmed) {
                    val trail = (padPx + thumbPx * 0.5f + p * travelPx).coerceAtMost(size.width)
                    drawRect(marker, Offset(0f, size.height * 0.3f), Size(trail, size.height * 0.4f))
                }
            }
            .border(inkWidth(design, 1.2f).coerceAtLeast(0.6.dp), edge, shape)
            .onSizeChanged { travelPx = (it.width - thumbPx - padPx * 2f).coerceAtLeast(1f) },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = if (confirmed) confirmedLabel else label,
            style = MaterialTheme.typography.labelLarge,
            color = if (confirmed) tones.success.onSubtle else scheme.onSurfaceVariant,
            maxLines = 1,
        )
        Box(
            modifier = Modifier
                .align(Alignment.CenterStart)
                .padding(4.dp)
                .offset { IntOffset((progress.value * travelPx).roundToInt(), 0) }
                .size(44.dp)
                .clip(thumbShape)
                .background(thumbFill, thumbShape)
                .border(1.4.dp, lerp(thumbFill, if (dark) Color.White else Color.Black, 0.3f), thumbShape)
                .pointerInput(enabled, confirmed) {
                    if (!enabled || confirmed) return@pointerInput
                    detectHorizontalDragGestures(
                        onDragEnd = {
                            scope.launch {
                                if (progress.value >= 0.82f) {
                                    haptics.confirm()
                                    progress.animateTo(1f, spring(dampingRatio = 0.82f, stiffness = 750f))
                                    latestOnConfirm()
                                } else {
                                    progress.animateTo(0f, spring(dampingRatio = 0.78f, stiffness = 620f))
                                }
                            }
                        },
                        onDragCancel = {
                            scope.launch { progress.animateTo(0f, spring(dampingRatio = 0.8f, stiffness = 620f)) }
                        },
                    ) { _, drag ->
                        scope.launch { progress.snapTo((progress.value + drag / travelPx).coerceIn(0f, 1f)) }
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = if (confirmed) Lucide.Check else Lucide.ArrowRight,
                contentDescription = null,
                modifier = Modifier.size(20.dp),
                tint = if (confirmed) scheme.surface else scheme.onPrimary,
            )
        }
    }
}

/**
 * Highlighter progress: a hand-inked capsule filled by a translucent marker swipe with a slanted
 * chisel end and a second overlapping pass, a threshold rule, and a crisp ink tick at [marker].
 */
@Composable
internal fun HighlighterTrackImpl(
    progress: Float,
    color: Color,
    modifier: Modifier,
    height: Dp,
    trackColor: Color,
    haloColor: Color,
    threshold: Float?,
    marker: Float?,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val cornerScale = design.config.cornerScale.coerceIn(0f, 1f)
    val clamped = progress.coerceIn(0f, 1f)
    val extra = if (threshold != null || marker != null) 8.dp else 0.dp
    val paperTrack = lerp(trackColor, paperColor(scheme, dark), if (dark) 0.25f else 0.45f)
    val inkColor = inkLine(scheme, dark, ink)
    val strokeDp = inkWidth(design, 1f)
    val overlap = 0.22f + 0.3f * highlight
    val fillPath = remember { Path() }
    val trackClip = remember { Path() }

    Canvas(modifier.fillMaxWidth().height(height + extra)) {
        if (size.width <= 0f || size.height <= 0f) return@Canvas
        val h = height.toPx()
        val top = (size.height - h) / 2f
        val r = (h / 2f) * cornerScale
        val radius = CornerRadius(r, r)
        drawRoundRect(paperTrack, Offset(0f, top), Size(size.width, h), radius)

        if (clamped > 0f) {
            val fillW = (size.width * clamped).coerceIn(h.coerceAtMost(size.width), size.width)
            val slant = (h * 0.7f).coerceAtMost(fillW)
            trackClip.reset()
            trackClip.addRoundRect(RoundRect(0f, top, size.width, top + h, radius))
            fillPath.reset()
            fillPath.moveTo(0f, top)
            fillPath.lineTo(fillW, top)
            fillPath.lineTo(fillW - slant, top + h)
            fillPath.lineTo(0f, top + h)
            fillPath.close()
            clipPath(trackClip) {
                drawPath(fillPath, color.copy(alpha = color.alpha * 0.88f))
                // Second marker pass along the lower half, where strokes overlap and deepen.
                if (highlight > 0.04f) {
                    translate(left = -slant * 0.35f, top = h * 0.38f) {
                        drawPath(fillPath, lerp(color, if (dark) Color.White else Color.Black, 0.18f).copy(alpha = overlap))
                    }
                }
            }
        }

        if (strokeDp > 0.dp) {
            val s = strokeDp.toPx()
            val half = s / 2f
            drawRoundRect(
                color = inkColor.copy(alpha = 0.8f),
                topLeft = Offset(half, top + half),
                size = Size((size.width - s).coerceAtLeast(0f), (h - s).coerceAtLeast(0f)),
                cornerRadius = CornerRadius((r - half).coerceAtLeast(0f), (r - half).coerceAtLeast(0f)),
                style = Stroke(width = s),
            )
        }

        threshold?.let { t ->
            val x = (size.width * t.coerceIn(0f, 1f)).coerceIn(2.dp.toPx(), (size.width - 2.dp.toPx()).coerceAtLeast(2.dp.toPx()))
            val cap = 1.5.dp.toPx()
            drawLine(haloColor, Offset(x, cap), Offset(x, size.height - cap), 7.dp.toPx(), StrokeCap.Round)
            drawLine(marginColor(dark), Offset(x, cap), Offset(x, size.height - cap), 2.4.dp.toPx(), StrokeCap.Round)
        }

        marker?.let { m ->
            val edge = (h / 2f).coerceAtMost(size.width / 2f)
            val x = (size.width * m.coerceIn(0f, 1f)).coerceIn(edge, (size.width - edge).coerceAtLeast(edge))
            drawLine(haloColor, Offset(x, 0f), Offset(x, size.height), 6.dp.toPx(), StrokeCap.Round)
            drawLine(scheme.onSurface, Offset(x, 0.5.dp.toPx()), Offset(x, size.height - 0.5.dp.toPx()), 2.2.dp.toPx(), StrokeCap.Square)
        }
    }
}

/** Index-tab strip behind `ConnectedChoice`. TopStart keeps the sliding pill aligned with its segments. */
@Composable
internal fun IndexTabChromeImpl(
    modifier: Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val lines = design.param(PARAM_LINES, DEFAULT_LINES)
    val shape = RoundedCornerShape(design.shapes.cornerRadius(12.dp))
    val edgeWidth = inkWidth(design, 1.1f)
    val rule = ruleColor(dark).copy(alpha = (if (dark) 0.1f else 0.32f) * lines)

    Box(
        modifier = modifier
            .clip(shape)
            .background(paperColor(scheme, dark), shape)
            .drawBehind {
                val y = size.height - 3.dp.toPx()
                drawLine(rule, Offset(8.dp.toPx(), y), Offset(size.width - 8.dp.toPx(), y), 1.dp.toPx())
            }
            .then(if (edgeWidth > 0.dp) Modifier.border(edgeWidth, inkLine(scheme, dark, ink).copy(alpha = 0.8f), shape) else Modifier),
        contentAlignment = Alignment.TopStart,
        content = content,
    )
}

/** Selected index tab: the caller's fill, an ink edge and a warm marker underline under the label. */
@Composable
internal fun IndexTabPillImpl(
    modifier: Modifier,
    fill: Color,
    borderColor: Color?,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val shape = RoundedCornerShape(design.shapes.cornerRadius(10.dp))
    val edge = borderColor ?: lerp(fill, if (fill.luminance() > 0.4f) Color.Black else Color.White, 0.35f)
    val edgeWidth = inkWidth(design, 1.2f).coerceAtLeast(if (borderColor != null) 0.8.dp else 0.dp)
    val wash = highlighterColor(dark).copy(alpha = (if (dark) 0.45f else 0.7f) * highlight)

    Box(
        modifier = modifier
            .clip(shape)
            .background(fill, shape)
            .drawBehind {
                if (highlight > 0.04f) {
                    val h = (size.height * 0.16f).coerceAtLeast(3.dp.toPx())
                    val inset = size.width * 0.2f
                    drawRect(wash, Offset(inset, size.height - h * 1.6f), Size(size.width - inset * 2f, h))
                }
            }
            .then(if (edgeWidth > 0.dp) Modifier.border(edgeWidth, edge.copy(alpha = 0.55f + 0.4f * ink), shape) else Modifier),
    )
}

/**
 * Icon with a soft slanted highlighter dab behind it. Inactive tints (onSurfaceVariant) stay clean
 * so only the emphasised icon, e.g. the active tab, gets marked.
 */
@Composable
internal fun HighlightedIconImpl(
    icon: ImageVector,
    contentDescription: String?,
    modifier: Modifier,
    tint: Color,
) {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.isDark()
    val highlight = LocalDesign.current.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val dab = highlighterColor(dark).copy(alpha = (if (dark) 0.26f else 0.42f) * highlight)
    val marks = highlight > 0.04f && tint.alpha > 0.5f && tint != scheme.onSurfaceVariant
    Icon(
        icon,
        contentDescription,
        modifier.drawBehind {
            if (!marks || size.minDimension <= 0f) return@drawBehind
            val band = size.height * 0.42f
            rotate(-12f) {
                drawRoundRect(
                    color = dab,
                    topLeft = Offset(-size.width * 0.08f, size.height * 0.5f),
                    size = Size(size.width * 1.16f, band),
                    cornerRadius = CornerRadius(band * 0.35f, band * 0.35f),
                )
            }
        },
        tint = tint,
    )
}
