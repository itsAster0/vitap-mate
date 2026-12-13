package vitapmate.ui.system

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.Button as M3Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton as M3IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedIconButton
import androidx.compose.material3.Slider as M3Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.Surface as M3Surface
import androidx.compose.material3.Switch as M3Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.composables.icons.lucide.ArrowRight
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.ui.AppTheme
import vitapmate.ui.ButtonSize
import vitapmate.ui.Feature
import vitapmate.ui.FloatingNavBarHeight
import vitapmate.ui.FloatingNavBarPad
import vitapmate.ui.rememberHaptics
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

const val HAIRLINE_SURFACE_ID = "hairline_flat"
const val AURORA_ATMOSPHERE_ID = "aurora_glow"
const val STARFIELD_ATMOSPHERE_ID = "starfield"

/** Built-in Material 3 Expressive pack: exact visual baseline of vitap-mate. */
object ExpressivePack : ThemePack {
    override val id = EXPRESSIVE_ID
    override val preset = DesignPreset(
        id = EXPRESSIVE_ID,
        label = "Material 3",
        tagline = "Expressive tonal surfaces & crisp springs",
        badge = "Default",
        config = DesignConfig.Default,
        previewPrimary = Color(0xFF4F46E5),
        previewSurface = Color(0xFFF5F3F3),
        previewAccent = Color(0xFF4F46E5),
        previewKind = PreviewKind.Rounded,
    )
    override val surfaces = listOf(ExpressiveSurfaceRenderer)
    override val controls = listOf(ExpressiveControlRenderer)
    override val navBars = listOf(ExpressiveNavBarRenderer)
}

/** Extra mix-and-match building blocks shipped in //design (minimal flat surface, ambient glows, extra palettes). */
object BuiltInExtrasPack : ThemePack {
    override val id = "builtin_extras"
    override val surfaces = listOf(HairlineFlatSurfaceRenderer)
    override val atmospheres = listOf(AuroraGlowAtmosphere, StarfieldAtmosphere)
    override val palettes = listOf(
        ThemePalette(
            id = "emerald",
            label = "Emerald",
            primarySwatch = Color(0xFF047857),
            accentSwatch = Color(0xFF10B981),
            surfaceSwatch = Color(0xFFF3F8F5),
            resolve = { dark, black -> seededColorScheme(Color(0xFF047857), dark, black) },
        ),
        ThemePalette(
            id = "rose",
            label = "Rose",
            primarySwatch = Color(0xFFBE123C),
            accentSwatch = Color(0xFFF43F5E),
            surfaceSwatch = Color(0xFFFBF4F6),
            resolve = { dark, black -> seededColorScheme(Color(0xFFBE123C), dark, black) },
        ),
        ThemePalette(
            id = "amber",
            label = "Amber",
            primarySwatch = Color(0xFFB45309),
            accentSwatch = Color(0xFFF59E0B),
            surfaceSwatch = Color(0xFFFBF8F2),
            resolve = { dark, black -> seededColorScheme(Color(0xFFB45309), dark, black) },
        ),
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
object ExpressiveSurfaceRenderer : SurfaceRenderer {
    override val id = EXPRESSIVE_ID
    override val label = "Material Tonal"

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape {
        if (LocalDesign.current.config.cornerScale <= 0.05f) return RectangleShape
        return when (role) {
            BadgeRole.Hero -> when (variant % 3) {
                0 -> MaterialShapes.Sunny.toShape()
                1 -> MaterialShapes.Cookie7Sided.toShape()
                else -> MaterialShapes.Cookie9Sided.toShape()
            }
            BadgeRole.Status -> when (variant) {
                0 -> MaterialShapes.Cookie9Sided.toShape()
                1 -> MaterialShapes.Sunny.toShape()
                2 -> MaterialShapes.Burst.toShape()
                else -> CircleShape
            }
            BadgeRole.Icon -> when (variant % 4) {
                0 -> MaterialShapes.Cookie7Sided.toShape()
                1 -> MaterialShapes.Sunny.toShape()
                2 -> MaterialShapes.Clover4Leaf.toShape()
                else -> LocalDesign.current.shapes.inset
            }
            BadgeRole.Avatar -> CircleShape
            BadgeRole.Watermark -> MaterialShapes.Cookie9Sided.toShape()
        }
    }

    @Composable
    override fun Container(
        role: SurfaceRole,
        modifier: Modifier,
        shape: Shape,
        fill: Color,
        borderColor: Color?,
        onClick: (() -> Unit)?,
        padding: PaddingValues,
        content: @Composable BoxScope.() -> Unit,
    ) {
        val design = LocalDesign.current
        val borderWidth = if (borderColor != null) (1f * design.config.borderScale).coerceAtLeast(0.5f).dp else 0.dp
        val m = modifier
            .clip(shape)
            .background(fill, shape)
            .then(if (borderColor != null && borderWidth > 0.dp) Modifier.border(borderWidth, borderColor, shape) else Modifier)
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(padding)
        Box(m, content = content)
    }
}

@Composable
fun DefaultBadge(
    shape: Shape,
    fill: Color,
    modifier: Modifier = Modifier,
    borderColor: Color? = null,
    content: @Composable BoxScope.() -> Unit,
) {
    val borderWidth = if (borderColor != null) (1.2f * LocalDesign.current.config.borderScale).coerceAtLeast(0.5f).dp else 0.dp
    Box(
        modifier
            .clip(shape)
            .background(fill, shape)
            .then(if (borderColor != null && borderWidth > 0.dp) Modifier.border(borderWidth, borderColor, shape) else Modifier),
        contentAlignment = Alignment.Center,
        content = content,
    )
}

@Composable
fun DefaultProgressTrack(
    progress: Float,
    color: Color,
    modifier: Modifier = Modifier,
    height: Dp = 8.dp,
    trackColor: Color = MaterialTheme.colorScheme.surfaceContainerHighest,
    haloColor: Color = AppTheme.colors.card,
    threshold: Float? = null,
    marker: Float? = null,
) {
    val ink = MaterialTheme.colorScheme.onSurface
    val cornerScale = LocalDesign.current.config.cornerScale
    val clamped = progress.coerceIn(0f, 1f)
    val extra = if (threshold != null || marker != null) 8.dp else 0.dp
    Canvas(modifier.fillMaxWidth().height(height + extra)) {
        if (size.width <= 1f || size.height <= 1f) return@Canvas
        val h = height.toPx()
        val top = (size.height - h) / 2f
        val r = (h / 2f) * cornerScale.coerceIn(0f, 1f)
        val radius = CornerRadius(r, r)
        val gap = if (threshold != null || marker != null) 3.dp.toPx() else 0f
        val width = (size.width * clamped).coerceIn(0f, size.width)
        val rest = if (width > 0f) width.coerceAtLeast(h) + gap else 0f
        if (rest < size.width) drawRoundRect(trackColor, Offset(rest, top), Size(size.width - rest, h), radius)
        if (width > 0f) drawRoundRect(color, Offset(0f, top), Size(width.coerceAtLeast(h), h), radius)
        threshold?.let { t ->
            val x = size.width * t.coerceIn(0f, 1f)
            val cap = 1.5.dp.toPx()
            drawLine(haloColor, Offset(x, cap), Offset(x, size.height - cap), 7.dp.toPx(), StrokeCap.Round)
            drawLine(ink, Offset(x, cap), Offset(x, size.height - cap), 3.dp.toPx(), StrokeCap.Round)
        }
        marker?.let { m ->
            val rad = 4.dp.toPx()
            val half = (h / 2f).coerceAtMost(size.width * 0.5f)
            val cx = (size.width * m.coerceIn(0f, 1f)).coerceIn(half, (size.width - half).coerceAtLeast(half))
            drawCircle(haloColor, rad + 2.dp.toPx(), Offset(cx, size.height / 2f))
            drawCircle(ink, rad, Offset(cx, size.height / 2f))
        }
    }
}

@Composable
fun DefaultSegmentedChrome(
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(modifier, content = content)
}

@Composable
fun DefaultSegmentedPill(
    modifier: Modifier = Modifier,
    fill: Color,
    borderColor: Color? = null,
) {
    val shape = LocalDesign.current.shapes.pill
    Box(
        modifier
            .clip(shape)
            .background(fill, shape)
            .then(if (borderColor != null) Modifier.border(1.dp, borderColor, shape) else Modifier),
    )
}

object HairlineFlatSurfaceRenderer : SurfaceRenderer {
    override val id = HAIRLINE_SURFACE_ID
    override val label = "Editorial Flat"

    @Composable
    override fun Container(
        role: SurfaceRole,
        modifier: Modifier,
        shape: Shape,
        fill: Color,
        borderColor: Color?,
        onClick: (() -> Unit)?,
        padding: PaddingValues,
        content: @Composable BoxScope.() -> Unit,
    ) {
        val scheme = MaterialTheme.colorScheme
        val design = LocalDesign.current
        val stroke = borderColor ?: scheme.outlineVariant.copy(alpha = if (role == SurfaceRole.Panel) 0.55f else 0.9f)
        val width = (1f * design.config.borderScale).coerceIn(0.5f, 2.5f).dp
        val flatFill = when (role) {
            SurfaceRole.TilePrimary -> fill
            SurfaceRole.Dialog, SurfaceRole.Sheet, SurfaceRole.Toast -> scheme.surface
            else -> lerp(scheme.background, fill, 0.35f)
        }
        val m = modifier
            .clip(shape)
            .background(flatFill, shape)
            .border(width, stroke, shape)
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(padding)
        Box(m, content = content)
    }

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape = when (role) {
        BadgeRole.Avatar -> LocalDesign.current.shapes.small
        else -> LocalDesign.current.shapes.chip
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
object ExpressiveControlRenderer : ControlRenderer {
    override val id = EXPRESSIVE_ID
    override val label = "Material 3"

    @Composable
    override fun Button(
        onPress: (() -> Unit)?,
        modifier: Modifier,
        kind: ButtonKind,
        size: ButtonSize,
        prefix: ImageVector?,
        content: @Composable RowScope.() -> Unit,
    ) {
        val scheme = MaterialTheme.colorScheme
        val shapes = ButtonDefaults.shapes(shape = LocalDesign.current.shapes.pill)
        val m = modifier.defaultMinSize(minHeight = size.min)
        val body: @Composable RowScope.() -> Unit = {
            prefix?.let { Icon(it, null, Modifier.size(18.dp)) }
            content()
        }
        val arrangement = Arrangement.spacedBy(size.gap, Alignment.CenterHorizontally)
        when (kind) {
            ButtonKind.Primary -> M3Button(
                onPress ?: {}, modifier = m, enabled = onPress != null, shapes = shapes, contentPadding = size.padding,
            ) { Row(horizontalArrangement = arrangement, verticalAlignment = Alignment.CenterVertically, content = body) }
            ButtonKind.Tonal -> FilledTonalButton(
                onPress ?: {}, modifier = m, enabled = onPress != null, shapes = shapes, contentPadding = size.padding,
            ) { Row(horizontalArrangement = arrangement, verticalAlignment = Alignment.CenterVertically, content = body) }
            ButtonKind.Outline -> OutlinedButton(
                onPress ?: {}, modifier = m, enabled = onPress != null, shapes = shapes, contentPadding = size.padding,
            ) { Row(horizontalArrangement = arrangement, verticalAlignment = Alignment.CenterVertically, content = body) }
            ButtonKind.Ghost -> TextButton(
                onPress ?: {}, modifier = m, enabled = onPress != null, shapes = shapes, contentPadding = size.padding,
            ) { Row(horizontalArrangement = arrangement, verticalAlignment = Alignment.CenterVertically, content = body) }
            ButtonKind.Danger -> M3Button(
                onPress ?: {},
                modifier = m,
                enabled = onPress != null,
                shapes = shapes,
                colors = ButtonDefaults.buttonColors(scheme.error, scheme.onError),
                contentPadding = size.padding,
            ) { Row(horizontalArrangement = arrangement, verticalAlignment = Alignment.CenterVertically, content = body) }
        }
    }

    @Composable
    override fun ActionButton(
        phase: ActionPhase,
        onPress: (() -> Unit)?,
        modifier: Modifier,
        size: ButtonSize,
        idleLabel: String,
        busyLabel: String,
        doneLabel: String,
        icon: ImageVector?,
    ) {
        val label = when (phase) {
            ActionPhase.Idle -> idleLabel
            ActionPhase.Busy -> busyLabel
            ActionPhase.Done -> doneLabel
        }
        Button(
            onPress = if (phase == ActionPhase.Idle) onPress else null,
            modifier = modifier,
            kind = ButtonKind.Primary,
            size = size,
            prefix = null,
        ) {
            when (phase) {
                ActionPhase.Busy -> CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
                ActionPhase.Done -> Icon(Lucide.Check, null, Modifier.size(18.dp))
                ActionPhase.Idle -> icon?.let { Icon(it, null, Modifier.size(18.dp)) }
            }
            Text(label, maxLines = 1)
        }
    }

    @Composable
    override fun IconAction(
        onPress: (() -> Unit)?,
        label: String,
        modifier: Modifier,
        kind: IconActionKind,
        content: @Composable () -> Unit,
    ) {
        val m = modifier.size(44.dp).semantics { contentDescription = label }
        val enabled = onPress != null
        val shapes = IconButtonDefaults.shapes(shape = LocalDesign.current.shapes.pill)
        when (kind) {
            IconActionKind.Plain -> M3IconButton(onPress ?: {}, modifier = m, enabled = enabled, content = content)
            IconActionKind.Tonal -> FilledTonalIconButton(onPress ?: {}, shapes = shapes, modifier = m, enabled = enabled, content = content)
            IconActionKind.Filled -> FilledIconButton(onPress ?: {}, shapes = shapes, modifier = m, enabled = enabled, content = content)
            IconActionKind.Outline -> OutlinedIconButton(
                onClick = onPress ?: {},
                shapes = shapes,
                modifier = m,
                enabled = enabled,
                border = IconButtonDefaults.outlinedIconButtonBorder(enabled).copy(width = 1.dp),
                content = content,
            )
        }
    }

    @Composable
    override fun ChoiceChip(
        selected: Boolean,
        onClick: () -> Unit,
        label: String,
        modifier: Modifier,
        icon: ImageVector?,
        enabled: Boolean,
    ) {
        FilterChip(
            selected = selected,
            onClick = onClick,
            label = { Text(label, maxLines = 1) },
            modifier = modifier,
            enabled = enabled,
            shape = LocalDesign.current.shapes.chip,
            leadingIcon = icon?.let { { Icon(it, null, Modifier.size(16.dp)) } },
        )
    }

    @Composable
    override fun Switch(
        checked: Boolean,
        onCheckedChange: ((Boolean) -> Unit)?,
        modifier: Modifier,
        enabled: Boolean,
    ) {
        M3Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            modifier = modifier,
            enabled = enabled,
            thumbContent = if (checked) ({ Icon(Lucide.Check, null, Modifier.size(SwitchDefaults.IconSize)) }) else null,
        )
    }

    @Composable
    override fun Slider(
        value: Float,
        onValueChange: (Float) -> Unit,
        modifier: Modifier,
        valueRange: ClosedFloatingPointRange<Float>,
        enabled: Boolean,
        onValueChangeFinished: (() -> Unit)?,
    ) {
        val state = remember(valueRange) { SliderState(value = value, trackRange = valueRange) }
        val coerced = value.coerceIn(valueRange.start, valueRange.endInclusive)
        if (state.value != coerced) state.value = coerced
        M3Slider(
            state = state,
            onValueChange = onValueChange,
            modifier = modifier,
            enabled = enabled,
            onValueChangeFinished = onValueChangeFinished,
        )
    }

    @Composable
    override fun SlideToConfirm(
        label: String,
        confirmedLabel: String,
        confirmed: Boolean,
        onConfirm: () -> Unit,
        modifier: Modifier,
        enabled: Boolean,
    ) {
        DefaultSlideToConfirm(label, confirmedLabel, confirmed, onConfirm, modifier, enabled)
    }
}

@Composable
fun DefaultSlideToConfirm(
    label: String,
    confirmedLabel: String,
    confirmed: Boolean,
    onConfirm: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val shapes = LocalDesign.current.shapes
    val haptics = rememberHaptics()
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val progress = remember { Animatable(if (confirmed) 1f else 0f) }
    var trackWidthPx by remember { mutableFloatStateOf(1f) }
    val thumbPx = with(density) { 44.dp.toPx() }
    val padPx = with(density) { 4.dp.toPx() }
    LaunchedEffect(confirmed) {
        progress.animateTo(if (confirmed) 1f else 0f, spring(dampingRatio = 0.85f, stiffness = 700f))
    }
    val trackFill by animateColorAsState(if (confirmed) tones.success.subtle else scheme.surfaceContainerHigh, label = "slide.track")
    val thumbFill by animateColorAsState(if (confirmed) tones.success.base else scheme.primary, label = "slide.thumb")
    Box(
        modifier
            .fillMaxWidth()
            .height(52.dp)
            .clip(shapes.pill)
            .background(trackFill)
            .border(1.dp, scheme.outlineVariant.copy(alpha = 0.5f), shapes.pill)
            .onSizeChanged { trackWidthPx = (it.width - thumbPx - padPx * 2f).coerceAtLeast(1f) },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            if (confirmed) confirmedLabel else label,
            style = MaterialTheme.typography.labelLarge,
            color = if (confirmed) tones.success.onSubtle else scheme.onSurfaceVariant,
            maxLines = 1,
        )
        Box(
            Modifier
                .align(Alignment.CenterStart)
                .padding(4.dp)
                .offset { IntOffset((progress.value * trackWidthPx).roundToInt(), 0) }
                .size(44.dp)
                .clip(shapes.pill)
                .background(thumbFill)
                .pointerInput(enabled, confirmed) {
                    if (!enabled || confirmed) return@pointerInput
                    detectHorizontalDragGestures(
                        onDragEnd = {
                            scope.launch {
                                if (progress.value >= 0.82f) {
                                    haptics.confirm()
                                    progress.animateTo(1f, spring(dampingRatio = 0.82f, stiffness = 750f))
                                    onConfirm()
                                } else {
                                    progress.animateTo(0f, spring(dampingRatio = 0.78f, stiffness = 620f))
                                }
                            }
                        },
                        onDragCancel = {
                            scope.launch { progress.animateTo(0f, spring(dampingRatio = 0.8f, stiffness = 620f)) }
                        },
                    ) { _, drag ->
                        scope.launch { progress.snapTo((progress.value + drag / trackWidthPx).coerceIn(0f, 1f)) }
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (confirmed) Lucide.Check else Lucide.ArrowRight,
                contentDescription = null,
                modifier = Modifier.size(20.dp),
                tint = if (confirmed) scheme.surface else scheme.onPrimary,
            )
        }
    }
}

object ExpressiveNavBarRenderer : NavBarRenderer {
    override val id = EXPRESSIVE_ID
    override val label = "Floating Pill"

    @Composable
    override fun Draw(
        tabs: List<Feature>,
        position: () -> Float,
        modifier: Modifier,
        trackModifier: Modifier,
        lift: () -> Float,
        dragVelocity: () -> Float,
        filledIcon: (Feature) -> ImageVector,
        itemModifier: @Composable (index: Int, feature: Feature) -> Modifier,
    ) {
        if (tabs.isEmpty()) return
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.surface.luminance() < 0.5f
        val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)
        val barShape = LocalDesign.current.shapes.pill

        val barBg = scheme.surfaceContainerHigh.copy(alpha = if (dark) 0.96f else 0.97f)
        val barRim = scheme.outlineVariant.copy(alpha = if (dark) 0.55f else 0.65f)
        val restPillFill = if (dark) scheme.onSurface.copy(alpha = 0.13f) else scheme.primaryContainer.copy(alpha = 0.72f)
        val restPillRim = if (dark) scheme.onSurface.copy(alpha = 0.10f) else scheme.primary.copy(alpha = 0.16f)
        val glassRim = if (dark) scheme.onSurface.copy(alpha = 0.42f) else scheme.primary.copy(alpha = 0.52f)
        val activeTint = if (dark) scheme.onSurface else scheme.onPrimaryContainer
        val inactiveTint = scheme.onSurfaceVariant
        val sheenColor = scheme.onSurface

        val latestPosition by rememberUpdatedState(position)
        val latestLift by rememberUpdatedState(lift)
        val latestVelocity by rememberUpdatedState(dragVelocity)
        val cornerScale = LocalDesign.current.config.cornerScale

        M3Surface(
            modifier = modifier
                .padding(horizontal = 12.dp)
                .widthIn(max = maxWidth)
                .fillMaxWidth()
                .height(FloatingNavBarHeight),
            shape = barShape,
            color = barBg,
            shadowElevation = (10f * LocalDesign.current.config.shadowScale).coerceAtLeast(0f).dp,
            tonalElevation = 2.dp,
        ) {
            Box(
                Modifier
                    .fillMaxSize()
                    .border(1.dp, barRim, barShape)
                    .then(trackModifier),
            ) {
                Box(
                    Modifier
                        .fillMaxSize()
                        .drawBehind {
                            val count = tabs.size
                            if (count <= 0) return@drawBehind
                            val pad = FloatingNavBarPad.toPx()
                            val trackW = (size.width - pad * 2f).coerceAtLeast(1f)
                            val trackH = (size.height - pad * 2f).coerceAtLeast(1f)
                            val pos = latestPosition().coerceIn(0f, (count - 1).toFloat())
                            val slotW = trackW / count

                            val liftNow = latestLift()
                            val frac = abs(pos - pos.roundToInt()) * 2f
                            val speedStretch = (abs(latestVelocity()) * 2.8f).coerceIn(0f, 1f)
                            val stretch = maxOf(frac * 0.15f, speedStretch * 0.18f) + liftNow * 0.06f

                            val pillW = (slotW * (1f + stretch)).coerceAtMost(trackW)
                            val extraH = pad * 1.1f * liftNow
                            val pillH = trackH + extraH
                            val centerX = pad + (pos + 0.5f) * slotW
                            val minLeft = pad - (pad * 0.5f * liftNow)
                            val maxLeft = (size.width - minLeft - pillW).coerceAtLeast(minLeft)
                            val left = (centerX - pillW * 0.5f).coerceIn(minLeft, maxLeft)
                            val top = (size.height - pillH) * 0.5f
                            val r = (pillH * 0.5f) * cornerScale.coerceIn(0f, 1f)
                            val radius = CornerRadius(r, r)

                            val activeMotion = maxOf(liftNow, frac * 0.7f)
                            val fillAlpha = restPillFill.alpha * (1f - liftNow * 0.35f)
                            drawRoundRect(
                                color = restPillFill.copy(alpha = fillAlpha),
                                topLeft = Offset(left, top),
                                size = Size(pillW, pillH),
                                cornerRadius = radius,
                            )

                            val sheenAlpha = (liftNow * 0.12f + frac * 0.06f).coerceIn(0f, 0.16f)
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

                Row(
                    Modifier.fillMaxSize().padding(FloatingNavBarPad),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    tabs.forEachIndexed { index, feature ->
                        SharedNavItem(
                            feature = feature,
                            index = index,
                            position = position,
                            activeTint = activeTint,
                            inactiveTint = inactiveTint,
                            filledIcon = filledIcon,
                            modifier = Modifier.weight(1f).fillMaxHeight().then(itemModifier(index, feature)),
                        )
                    }
                }
            }
        }
    }
}

/** Shared tab item composable reusable by any [NavBarRenderer] in theme modules. */
@Composable
fun SharedNavItem(
    feature: Feature,
    index: Int,
    position: () -> Float,
    activeTint: Color,
    inactiveTint: Color,
    filledIcon: (Feature) -> ImageVector,
    modifier: Modifier = Modifier,
) {
    val controls = LocalDesign.current.controls
    val baseIcon = remember(feature.id, feature.icon, controls) { controls.iconOverride(feature.id) ?: feature.icon }
    val filled = remember(feature.id, baseIcon, controls) { controls.iconOverride(feature.id) ?: filledIcon(feature) }
    val latestPosition by rememberUpdatedState(position)
    val emphasized by remember(index) { derivedStateOf { abs(latestPosition() - index) < 0.5f } }
    val labelStyle = MaterialTheme.typography.labelSmall.copy(
        fontSize = 10.5.sp,
        lineHeight = 12.sp,
        letterSpacing = 0.sp,
        fontWeight = if (emphasized) FontWeight.SemiBold else FontWeight.Medium,
    )

    Column(
        modifier.padding(horizontal = 2.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Box(
            Modifier
                .size(21.dp)
                .graphicsLayer {
                    val p = (1f - abs(latestPosition() - index)).coerceIn(0f, 1f)
                    val s = 1f + 0.07f * p
                    scaleX = s
                    scaleY = s
                },
            contentAlignment = Alignment.Center,
        ) {
            controls.ThemedIcon(
                icon = baseIcon,
                contentDescription = null,
                modifier = Modifier.fillMaxSize().graphicsLayer {
                    alpha = 1f - (1f - abs(latestPosition() - index)).coerceIn(0f, 1f)
                },
                tint = inactiveTint,
            )
            controls.ThemedIcon(
                icon = filled,
                contentDescription = null,
                modifier = Modifier.fillMaxSize().graphicsLayer {
                    alpha = (1f - abs(latestPosition() - index)).coerceIn(0f, 1f)
                },
                tint = activeTint,
            )
        }
        BasicText(
            feature.label,
            style = labelStyle,
            color = { lerp(inactiveTint, activeTint, (1f - abs(latestPosition() - index)).coerceIn(0f, 1f)) },
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

object AuroraGlowAtmosphere : AtmosphereRenderer {
    override val id = AURORA_ATMOSPHERE_ID
    override val label = "Aurora Glow"

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) {
        val scheme = MaterialTheme.colorScheme
        val reduced = isReducedMotion()
        val phase = if (reduced) 0.25f else {
            val transition = rememberInfiniteTransition(label = "aurora")
            val t by transition.animateFloat(
                0f,
                1f,
                infiniteRepeatable(tween(14_000, easing = LinearEasing), RepeatMode.Restart),
                label = "aurora.phase",
            )
            t
        }
        Canvas(modifier) {
            if (size.width <= 1f || size.height <= 1f) return@Canvas
            val a = (0.18f * intensity).coerceIn(0f, 0.28f)
            val rad = phase * (2f * PI.toFloat())
            val c1 = Offset(size.width * (0.25f + 0.18f * cos(rad)), size.height * 0.08f)
            val c2 = Offset(size.width * (0.78f + 0.14f * sin(rad)), size.height * 0.14f)
            drawCircle(
                Brush.radialGradient(listOf(scheme.primary.copy(alpha = a), Color.Transparent), c1, size.width * 0.65f),
                radius = size.width * 0.65f,
                center = c1,
            )
            drawCircle(
                Brush.radialGradient(listOf(scheme.tertiary.copy(alpha = a * 0.85f), Color.Transparent), c2, size.width * 0.55f),
                radius = size.width * 0.55f,
                center = c2,
            )
        }
    }
}

object StarfieldAtmosphere : AtmosphereRenderer {
    override val id = STARFIELD_ATMOSPHERE_ID
    override val label = "Starfield"

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) {
        val color = MaterialTheme.colorScheme.primary
        val reduced = isReducedMotion()
        val phase = if (reduced) 0.5f else {
            val transition = rememberInfiniteTransition(label = "stars")
            val t by transition.animateFloat(
                0f,
                1f,
                infiniteRepeatable(tween(6_000, easing = LinearEasing), RepeatMode.Restart),
                label = "stars.phase",
            )
            t
        }
        val count = (18 + (intensity * 24).roundToInt()).coerceIn(10, 42)
        Canvas(modifier) {
            for (i in 0 until count) {
                val fx = ((i * 73 + 19) % 97) / 97f
                val fy = ((i * 41 + 11) % 89) / 89f
                val twinkle = 0.25f + 0.75f * (0.5f + 0.5f * sin((phase * 2f * PI.toFloat()) + i * 1.7f))
                val r = (1.1f + (i % 3) * 0.65f).dp.toPx()
                drawCircle(
                    color = color.copy(alpha = (0.14f + 0.22f * intensity) * twinkle),
                    radius = r,
                    center = Offset(fx * size.width, fy * size.height * 0.65f),
                )
            }
        }
    }
}
