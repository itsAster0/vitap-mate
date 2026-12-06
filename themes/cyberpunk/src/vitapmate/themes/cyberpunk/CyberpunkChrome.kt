@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)

package vitapmate.themes.cyberpunk

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import vitapmate.ui.AppTheme
import vitapmate.ui.ButtonSize
import vitapmate.ui.Feature
import vitapmate.ui.FloatingNavBarHeight
import vitapmate.ui.FloatingNavBarPad
import vitapmate.ui.rememberHaptics
import vitapmate.ui.system.ActionPhase
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.ButtonKind
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.SharedNavItem
import vitapmate.ui.system.SurfaceRole
import vitapmate.ui.system.isReducedMotion
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

private const val DISABLED_ALPHA = 0.42f

// region Surfaces

/** Per-role frame recipe: default-bevel cut (dp), silhouette, bloom share and corner tick length (dp). */
internal class RoleChrome(val cut: Float, val asymmetric: Boolean, val glow: Float, val tick: Float)

internal fun roleChrome(role: SurfaceRole): RoleChrome = when (role) {
    SurfaceRole.Card -> RoleChrome(cut = 12f, asymmetric = true, glow = 0.6f, tick = 14f)
    SurfaceRole.Dialog, SurfaceRole.Sheet -> RoleChrome(cut = 16f, asymmetric = true, glow = 0.9f, tick = 18f)
    SurfaceRole.Panel -> RoleChrome(cut = 8f, asymmetric = false, glow = 0f, tick = 0f)
    SurfaceRole.Tile -> RoleChrome(cut = 9f, asymmetric = false, glow = 0.4f, tick = 9f)
    SurfaceRole.TilePrimary -> RoleChrome(cut = 10f, asymmetric = true, glow = 0.9f, tick = 11f)
    SurfaceRole.Toast -> RoleChrome(cut = 10f, asymmetric = true, glow = 1f, tick = 10f)
    SurfaceRole.Chip -> RoleChrome(cut = 5f, asymmetric = false, glow = 0f, tick = 0f)
    SurfaceRole.Input -> RoleChrome(cut = 6f, asymmetric = false, glow = 0f, tick = 6f)
    SurfaceRole.TopBar -> RoleChrome(cut = 0f, asymmetric = false, glow = 0f, tick = 0f)
}

private fun CyberInk.rimFor(role: SurfaceRole): Color = when (role) {
    SurfaceRole.Panel, SurfaceRole.Chip -> line
    SurfaceRole.Input -> cyan.copy(alpha = 0.35f)
    SurfaceRole.TilePrimary, SurfaceRole.Toast, SurfaceRole.Dialog -> cyan.copy(alpha = if (dark) 0.7f else 0.6f)
    SurfaceRole.Card, SurfaceRole.Sheet, SurfaceRole.Tile, SurfaceRole.TopBar -> cyan.copy(alpha = if (dark) 0.34f else 0.38f)
}

@Composable
internal fun CyberContainer(
    role: SurfaceRole,
    modifier: Modifier,
    fill: Color,
    borderColor: Color?,
    onClick: (() -> Unit)?,
    padding: PaddingValues,
    content: @Composable BoxScope.() -> Unit,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val hot = onClick != null && pressed
    val chrome = roleChrome(role)
    val frame = if (role == SurfaceRole.TopBar) {
        // The top bar stays a flat slab; its telemetry rule comes from TopBarDecoration.
        Modifier.drawBehind { if (fill.alpha > ALPHA_EPS) drawRect(fill) }
    } else {
        val ticks = chrome.tick > 0f
        Modifier.hudFrame(
            fill = if (hot) lerp(fill, ink.cyan, 0.08f) else fill,
            rim = if (hot) ink.cyan else borderColor ?: ink.rimFor(role),
            cut = t.cut(chrome.cut),
            asymmetric = chrome.asymmetric,
            rimWidth = t.rim(),
            glow = ink.glow(t) * if (hot) maxOf(chrome.glow, 0.6f) * 1.6f else chrome.glow,
            tickA = if (ticks) ink.cyanTick(t) else Color.Transparent,
            tickB = if (ticks) ink.magentaTick(t) else Color.Transparent,
            tickLen = chrome.tick.dp,
            sheen = if (role == SurfaceRole.Panel || role == SurfaceRole.Chip) Color.Transparent else ink.sheen(t),
        )
    }
    val click = if (onClick != null) {
        Modifier.clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
    } else {
        Modifier
    }
    Box(modifier.then(frame).then(click).padding(padding), content = content)
}

@Composable
internal fun CyberBadge(
    role: BadgeRole,
    fill: Color,
    modifier: Modifier,
    borderColor: Color?,
    content: @Composable BoxScope.() -> Unit,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val shape = remember(role, t.bevel) { cyberBadgeShape(role, t) }
    val asymmetric = role == BadgeRole.Icon
    val rim = borderColor ?: when (role) {
        BadgeRole.Watermark -> Color.Transparent
        BadgeRole.Icon -> ink.cyan.copy(alpha = 0.5f)
        BadgeRole.Avatar -> ink.cyan.copy(alpha = 0.7f)
        BadgeRole.Hero, BadgeRole.Status -> ink.edge(ink.cyan)
    }
    val glow = ink.glow(t) * when (role) {
        BadgeRole.Hero -> 1f
        BadgeRole.Status -> 0.75f
        BadgeRole.Avatar -> 0.55f
        BadgeRole.Icon -> 0.35f
        BadgeRole.Watermark -> 0f
    }
    val reticles = role == BadgeRole.Hero || role == BadgeRole.Status
    val sheen = if (role == BadgeRole.Watermark) Color.Transparent else ink.sheen(t)
    val tickA = ink.cyanTick(t)
    val tickB = ink.magentaTick(t)
    val rimDp = t.rim(if (role == BadgeRole.Hero) 1.4f else 1f)

    Box(
        modifier
            .drawBehind {
                drawNeonHalo(cyberChamferPath(size.width, size.height, badgeCutPx(role, t), asymmetric), rim, rimDp.toPx(), glow)
            }
            .clip(shape)
            .drawWithContent {
                val w = size.width
                val h = size.height
                val cut = badgeCutPx(role, t)
                if (fill.alpha > ALPHA_EPS) drawRect(fill)
                if (sheen.alpha > ALPHA_EPS) {
                    drawRect(Brush.verticalGradient(listOf(sheen, Color.Transparent), startY = 0f, endY = h * 0.7f))
                }
                drawContent()
                val rimPx = rimDp.toPx()
                if (rim.alpha > ALPHA_EPS && rimPx > 0f) {
                    drawPath(
                        cyberChamferPath(w, h, cut, asymmetric, rimPx / 2f),
                        rim,
                        style = Stroke(width = rimPx, join = StrokeJoin.Miter),
                    )
                }
                if (reticles) drawChamferReticles(w, h, cut, 3.dp.toPx(), tickA, tickB, maxOf(rimPx, 1f) * 1.3f)
            },
        contentAlignment = Alignment.Center,
        content = content,
    )
}

/**
 * 6dp telemetry rule: a glowing cyan hairline that drops into 45° bracket feet at both ends, micro
 * status dashes beside each foot and a magenta diamond in a gap at the centre. Static at rest.
 */
@Composable
internal fun CyberTopBarRule(modifier: Modifier) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val line = ink.cyan.copy(alpha = if (ink.dark) 0.85f else 0.75f)
    val bloom = ink.cyan.copy(alpha = 0.22f * ink.glow(t))
    val dash = ink.cyan.copy(alpha = 0.5f)
    val volt = ink.volt.copy(alpha = 0.8f)
    val diamond = ink.magenta.copy(alpha = (0.5f + 0.5f * t.chroma).coerceIn(0f, 1f))
    Canvas(modifier.fillMaxWidth().height(6.dp)) {
        val w = size.width
        val h = size.height
        if (w < 64.dp.toPx()) return@Canvas
        val stroke = 1.dp.toPx()
        val y0 = stroke
        val foot = h - stroke / 2f
        val run = foot - y0
        val cx = w / 2f
        val gapHalf = 7.dp.toPx()
        val rule = Path().apply {
            moveTo(0f, foot)
            lineTo(run, y0)
            lineTo(cx - gapHalf, y0)
            moveTo(cx + gapHalf, y0)
            lineTo(w - run, y0)
            lineTo(w, foot)
        }
        if (bloom.alpha > ALPHA_EPS) drawPath(rule, bloom, style = Stroke(width = stroke * 4f, join = StrokeJoin.Miter))
        drawPath(rule, line, style = Stroke(width = stroke, join = StrokeJoin.Miter))

        val dashW = 5.dp.toPx()
        val dashGap = 3.dp.toPx()
        val dy = h - 1.5.dp.toPx()
        val start = run + 6.dp.toPx()
        for (i in 0 until 4) {
            val x = start + i * (dashW + dashGap)
            drawLine(dash.copy(alpha = dash.alpha * (1f - i * 0.2f)), Offset(x, dy), Offset(x + dashW, dy), stroke)
        }
        for (i in 0 until 3) {
            val x = w - start - dashW - i * (dashW + dashGap)
            drawLine(if (i == 0) volt else dash.copy(alpha = dash.alpha * 0.7f), Offset(x, dy), Offset(x + dashW, dy), stroke)
        }

        val r = 2.6.dp.toPx()
        val gem = diamondPath(cx, h / 2f, r)
        if (bloom.alpha > ALPHA_EPS) drawPath(gem, diamond.copy(alpha = diamond.alpha * 0.3f), style = Stroke(width = stroke * 3f))
        drawPath(gem, diamond)
    }
}

// endregion

// region Buttons

private class HudLook(
    val fill: Color,
    val fg: Color,
    val rim: Color,
    val tickA: Color,
    val tickB: Color,
    val glow: Float,
)

private val HighlightTick = Color.White.copy(alpha = 0.8f)

private fun buttonLook(kind: ButtonKind, s: ColorScheme, ink: CyberInk, t: CyberTuning, hot: Boolean): HudLook = when (kind) {
    ButtonKind.Primary -> HudLook(
        fill = if (hot) lerp(s.primary, Color.White, 0.2f) else s.primary,
        fg = s.onPrimary,
        rim = ink.edge(s.primary),
        tickA = HighlightTick,
        tickB = ink.magentaTick(t),
        glow = 1f,
    )
    ButtonKind.Tonal -> HudLook(
        fill = if (hot) lerp(s.primaryContainer, s.primary, 0.18f) else s.primaryContainer,
        fg = s.onPrimaryContainer,
        rim = s.primary.copy(alpha = 0.55f),
        tickA = ink.cyanTick(t),
        tickB = ink.magentaTick(t),
        glow = 0.5f,
    )
    ButtonKind.Outline -> HudLook(
        fill = s.primary.copy(alpha = if (hot) 0.16f else 0.05f),
        fg = s.primary,
        rim = s.primary.copy(alpha = 0.9f),
        tickA = ink.cyanTick(t),
        tickB = ink.magentaTick(t),
        glow = 0.7f,
    )
    ButtonKind.Ghost -> HudLook(
        fill = if (hot) s.primary.copy(alpha = 0.12f) else Color.Transparent,
        fg = s.primary,
        rim = if (hot) s.primary.copy(alpha = 0.6f) else Color.Transparent,
        tickA = Color.Transparent,
        tickB = Color.Transparent,
        glow = 0f,
    )
    ButtonKind.Danger -> HudLook(
        fill = if (hot) lerp(s.error, Color.White, 0.18f) else s.error,
        fg = s.onError,
        rim = ink.edge(s.error),
        tickA = HighlightTick,
        tickB = s.secondary.copy(alpha = t.chroma),
        glow = 0.9f,
    )
}

@Composable
private fun labelStyle() = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.Bold, letterSpacing = 0.6.sp)

@Composable
internal fun CyberButton(
    onPress: (() -> Unit)?,
    modifier: Modifier,
    kind: ButtonKind,
    size: ButtonSize,
    prefix: ImageVector?,
    content: @Composable RowScope.() -> Unit,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val enabled = onPress != null
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val hot = enabled && pressed
    val look = buttonLook(kind, MaterialTheme.colorScheme, ink, t, hot)

    Row(
        modifier = modifier
            .defaultMinSize(minHeight = size.min)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .hudFrame(
                fill = look.fill,
                rim = look.rim,
                cut = t.cut(8f),
                asymmetric = kind != ButtonKind.Ghost,
                rimWidth = t.rim(),
                glow = if (enabled) ink.glow(t) * look.glow * (if (hot) 1.8f else 1f) else 0f,
                tickA = look.tickA,
                tickB = look.tickB,
                tickLen = 7.dp,
            )
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = { onPress?.invoke() },
            )
            .padding(size.padding),
        horizontalArrangement = Arrangement.spacedBy(size.gap, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CompositionLocalProvider(LocalContentColor provides look.fg, LocalTextStyle provides labelStyle()) {
            prefix?.let { Icon(it, null, Modifier.size(18.dp)) }
            content()
        }
    }
}

@Composable
internal fun CyberActionButton(
    phase: ActionPhase,
    onPress: (() -> Unit)?,
    modifier: Modifier,
    size: ButtonSize,
    idleLabel: String,
    busyLabel: String,
    doneLabel: String,
    icon: ImageVector?,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val enabled = phase == ActionPhase.Idle && onPress != null
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val hot = enabled && pressed

    val fill by animateColorAsState(
        targetValue = when (phase) {
            ActionPhase.Idle -> if (hot) lerp(s.primary, Color.White, 0.2f) else s.primary
            ActionPhase.Busy -> s.primaryContainer
            ActionPhase.Done -> tones.success.base
        },
        label = "cyber.action.fill",
    )
    val fg = when (phase) {
        ActionPhase.Idle -> s.onPrimary
        ActionPhase.Busy -> s.onPrimaryContainer
        ActionPhase.Done -> if (ink.dark) s.surface else Color.White
    }
    val label = when (phase) {
        ActionPhase.Idle -> idleLabel
        ActionPhase.Busy -> busyLabel
        ActionPhase.Done -> doneLabel
    }
    val rim = if (phase == ActionPhase.Done) ink.edge(tones.success.base) else ink.edge(s.primary)
    val glow = ink.glow(t) * when {
        phase == ActionPhase.Busy -> 0.3f
        hot -> 1.8f
        else -> 1f
    }

    Row(
        modifier = modifier
            .defaultMinSize(minHeight = size.min)
            .alpha(if (phase == ActionPhase.Idle && onPress == null) DISABLED_ALPHA else 1f)
            .hudFrame(
                fill = fill,
                rim = rim,
                cut = t.cut(8f),
                asymmetric = true,
                rimWidth = t.rim(),
                glow = glow,
                tickA = if (phase == ActionPhase.Busy) ink.cyanTick(t) else HighlightTick,
                tickB = ink.magentaTick(t),
                tickLen = 7.dp,
            )
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = { onPress?.invoke() },
            )
            .padding(size.padding),
        horizontalArrangement = Arrangement.spacedBy(size.gap, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CompositionLocalProvider(LocalContentColor provides fg, LocalTextStyle provides labelStyle()) {
            when (phase) {
                ActionPhase.Busy -> VoltageBusy(fg, Modifier.size(width = 26.dp, height = 12.dp))
                ActionPhase.Done -> Icon(CyberpunkIcons.Check, null, Modifier.size(16.dp))
                ActionPhase.Idle -> icon?.let { Icon(it, null, Modifier.size(18.dp)) }
            }
            Text(label, maxLines = 1)
        }
    }
}

/** Four slanted voltage bars with a charge pulse running through them; frozen when motion is reduced. */
@Composable
private fun VoltageBusy(color: Color, modifier: Modifier) {
    val step = if (isReducedMotion()) {
        1
    } else {
        val transition = rememberInfiniteTransition(label = "cyber.busy")
        val raw by transition.animateFloat(
            initialValue = 0f,
            targetValue = 4f,
            animationSpec = infiniteRepeatable(tween(560, easing = LinearEasing), RepeatMode.Restart),
            label = "cyber.busy.step",
        )
        floor(raw).toInt() % 4
    }
    Canvas(modifier) {
        val count = 4
        val gap = 2.dp.toPx()
        val skew = size.height * 0.6f
        val barW = ((size.width - skew - gap * (count - 1)) / count).coerceAtLeast(1f)
        for (i in 0 until count) {
            val alpha = when {
                i == step -> 1f
                (i + 1) % count == step -> 0.5f
                else -> 0.2f
            }
            drawPath(parallelogram(i * (barW + gap), 0f, barW, size.height, skew), color.copy(alpha = alpha))
        }
    }
}

@Composable
internal fun CyberIconAction(
    onPress: (() -> Unit)?,
    label: String,
    modifier: Modifier,
    kind: IconActionKind,
    content: @Composable () -> Unit,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    val enabled = onPress != null
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val hot = enabled && pressed
    val look = when (kind) {
        IconActionKind.Plain -> HudLook(
            fill = if (hot) s.primary.copy(alpha = 0.12f) else Color.Transparent,
            fg = s.onSurface,
            rim = if (hot) s.primary.copy(alpha = 0.6f) else Color.Transparent,
            tickA = Color.Transparent,
            tickB = Color.Transparent,
            glow = 0f,
        )
        IconActionKind.Tonal -> HudLook(
            fill = if (hot) lerp(s.secondaryContainer, s.primary, 0.12f) else s.secondaryContainer,
            fg = s.onSecondaryContainer,
            rim = s.primary.copy(alpha = 0.35f),
            tickA = ink.cyanTick(t),
            tickB = Color.Transparent,
            glow = 0.3f,
        )
        IconActionKind.Outline -> HudLook(
            fill = s.primary.copy(alpha = if (hot) 0.14f else 0.04f),
            fg = s.primary,
            rim = s.primary.copy(alpha = 0.8f),
            tickA = ink.cyanTick(t),
            tickB = ink.magentaTick(t),
            glow = 0.6f,
        )
        IconActionKind.Filled -> HudLook(
            fill = if (hot) lerp(s.primary, Color.White, 0.2f) else s.primary,
            fg = s.onPrimary,
            rim = ink.edge(s.primary),
            tickA = HighlightTick,
            tickB = ink.magentaTick(t),
            glow = 1f,
        )
    }

    Box(
        modifier = modifier
            .size(44.dp)
            .semantics { contentDescription = label }
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .hudFrame(
                fill = look.fill,
                rim = look.rim,
                cut = t.cut(6f),
                asymmetric = true,
                rimWidth = t.rim(),
                glow = if (enabled) ink.glow(t) * look.glow * (if (hot) 1.8f else 1f) else 0f,
                tickA = look.tickA,
                tickB = look.tickB,
                tickLen = 5.dp,
            )
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = { onPress?.invoke() },
            ),
        contentAlignment = Alignment.Center,
    ) {
        CompositionLocalProvider(LocalContentColor provides look.fg) { content() }
    }
}

@Composable
internal fun CyberChoiceChip(
    selected: Boolean,
    onClick: () -> Unit,
    label: String,
    modifier: Modifier,
    icon: ImageVector?,
    enabled: Boolean,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val base = when {
        !selected -> s.surfaceContainerLow
        ink.dark -> lerp(s.surfaceContainerLow, s.primary, 0.18f)
        else -> s.primaryContainer
    }
    val fill = if (enabled && pressed) lerp(base, s.primary, 0.1f) else base
    val fg = when {
        !selected -> s.onSurfaceVariant
        ink.dark -> s.primary
        else -> s.onPrimaryContainer
    }

    Row(
        modifier = modifier
            .defaultMinSize(minHeight = 36.dp)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .hudFrame(
                fill = fill,
                rim = if (selected) s.primary else s.outlineVariant,
                cut = t.cut(5f),
                asymmetric = true,
                rimWidth = t.rim(),
                glow = if (selected) ink.glow(t) * 0.7f else 0f,
                tickA = if (selected) ink.cyanTick(t) else Color.Transparent,
                tickB = if (selected) ink.magentaTick(t) else Color.Transparent,
                tickLen = 5.dp,
            )
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Tab,
                onClick = onClick,
            )
            .padding(horizontal = 12.dp, vertical = 7.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CompositionLocalProvider(
            LocalContentColor provides fg,
            LocalTextStyle provides MaterialTheme.typography.labelMedium.copy(
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
            ),
        ) {
            if (icon != null) {
                Icon(icon, null, Modifier.size(16.dp))
            } else {
                // A status LED in every chip keeps widths stable when the selection moves.
                StatusLed(selected, ink, t, Modifier.size(7.dp))
            }
            Text(label, maxLines = 1)
        }
    }
}

@Composable
private fun StatusLed(on: Boolean, ink: CyberInk, t: CyberTuning, modifier: Modifier) {
    val muted = MaterialTheme.colorScheme.outline
    val core = lerp(ink.cyan, ink.magenta, t.chroma)
    val bloom = core.copy(alpha = 0.25f * ink.glow(t))
    Canvas(modifier) {
        val r = size.minDimension / 2f
        val gem = diamondPath(center.x, center.y, r)
        if (on) {
            if (bloom.alpha > ALPHA_EPS) drawCircle(bloom, radius = r * 2f, center = center)
            drawPath(gem, core)
        } else {
            drawPath(gem, muted, style = Stroke(width = 1.dp.toPx(), join = StrokeJoin.Miter))
        }
    }
}

// endregion

// region Switch, slider, slide-to-confirm

/** Angular circuit switch: chamfered rail, energised trace behind the thumb and an LED core. */
@Composable
internal fun CyberSwitch(
    checked: Boolean,
    onCheckedChange: ((Boolean) -> Unit)?,
    modifier: Modifier,
    enabled: Boolean,
) {
    val design = LocalDesign.current
    val t = design.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    val frac by animateFloatAsState(
        targetValue = if (checked) 1f else 0f,
        animationSpec = design.motion.fastSpatialSpec(),
        label = "cyber.switch",
    )
    val trackOn = if (ink.dark) lerp(s.surfaceContainerHigh, s.primary, 0.22f) else s.primaryContainer
    val ledOn = lerp(s.onPrimary, ink.magenta, t.chroma)
    val glow = ink.glow(t)
    val toggle = if (onCheckedChange != null) {
        Modifier.toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onCheckedChange)
    } else {
        Modifier
    }

    Canvas(
        modifier
            .size(width = 52.dp, height = 30.dp)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .then(toggle),
    ) {
        val p = frac.coerceIn(0f, 1f)
        val rimPx = t.rim().toPx()
        val w = size.width
        val h = size.height
        drawHudFrame(
            w = w,
            h = h,
            fill = lerp(s.surfaceContainerHighest, trackOn, p),
            rim = lerp(s.outline, s.primary, p),
            cutPx = t.cut(7f).toPx(),
            asymmetric = true,
            rimPx = rimPx,
            glow = glow * p,
        )

        val pad = 4.dp.toPx()
        val thumb = h - pad * 2f
        val thumbX = pad + (w - pad * 2f - thumb) * p
        val midY = h / 2f
        val trace = 1.dp.toPx()
        if (p > 0.02f) {
            val node = 3.dp.toPx()
            drawRect(s.primary.copy(alpha = p), Offset(pad + 2.dp.toPx(), midY - node / 2f), Size(node, node))
            drawLine(s.primary.copy(alpha = 0.6f * p), Offset(pad + 2.dp.toPx() + node, midY), Offset(thumbX, midY), trace)
        }
        if (p < 0.98f) {
            val tickH = 6.dp.toPx()
            val tx = w - pad - 5.dp.toPx()
            val off = s.onSurfaceVariant.copy(alpha = 0.55f * (1f - p))
            drawLine(off, Offset(tx, midY - tickH / 2f), Offset(tx, midY + tickH / 2f), trace)
            drawLine(off, Offset(tx - 3.dp.toPx(), midY - tickH / 2f), Offset(tx - 3.dp.toPx(), midY + tickH / 2f), trace)
        }

        translate(left = thumbX, top = pad) {
            val thumbFill = lerp(s.outline, s.primary, p)
            drawHudFrame(
                w = thumb,
                h = thumb,
                fill = thumbFill,
                rim = lerp(s.outline, ink.edge(s.primary), p),
                cutPx = thumb * octFraction(t.bevel),
                asymmetric = false,
                rimPx = rimPx,
                glow = glow * p * 1.2f,
            )
            val core = lerp(s.surfaceContainerHigh, ledOn, p)
            val r = thumb * 0.2f
            if (p > 0.02f && glow > 0.01f) drawCircle(core.copy(alpha = 0.3f * glow * p), radius = r * 2f, center = Offset(thumb / 2f, thumb / 2f))
            drawPath(diamondPath(thumb / 2f, thumb / 2f, r), core)
        }
    }
}

/** Stepped voltage slider: rising slanted bars charge cyan→magenta up to a chamfered thumb. */
@Composable
internal fun CyberSlider(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier,
    valueRange: ClosedFloatingPointRange<Float>,
    enabled: Boolean,
    onValueChangeFinished: (() -> Unit)?,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    val span = (valueRange.endInclusive - valueRange.start).coerceAtLeast(1e-6f)
    val fraction = ((value - valueRange.start) / span).coerceIn(0f, 1f)
    val latestOnValueChange by rememberUpdatedState(onValueChange)
    val latestOnFinished by rememberUpdatedState(onValueChangeFinished)
    val latestRange by rememberUpdatedState(valueRange)
    var widthPx by remember { mutableFloatStateOf(1f) }
    val thumbPx = with(LocalDensity.current) { 16.dp.toPx() }

    fun dispatchAtX(x: Float) {
        val usable = (widthPx - thumbPx).coerceAtLeast(1f)
        val norm = ((x - thumbPx * 0.5f) / usable).coerceIn(0f, 1f)
        val range = latestRange
        val mapped = range.start + norm * (range.endInclusive - range.start)
        latestOnValueChange(mapped.coerceIn(range.start, range.endInclusive))
    }

    val inactive = s.outlineVariant
    val glow = ink.glow(t)
    val laser = ink.magenta.copy(alpha = (0.4f + 0.6f * t.chroma).coerceIn(0f, 1f))

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(36.dp)
            .alpha(if (enabled) 1f else DISABLED_ALPHA)
            .onSizeChanged { widthPx = it.width.toFloat().coerceAtLeast(1f) }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                detectTapGestures { offset ->
                    dispatchAtX(offset.x)
                    latestOnFinished?.invoke()
                }
            }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                detectHorizontalDragGestures(
                    onDragStart = { offset -> dispatchAtX(offset.x) },
                    onDragEnd = { latestOnFinished?.invoke() },
                    onDragCancel = { latestOnFinished?.invoke() },
                ) { change, _ ->
                    change.consume()
                    dispatchAtX(change.position.x)
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val padX = thumbPx / 2f
            val trackW = (size.width - padX * 2f).coerceAtLeast(12f)
            val maxH = 16.dp.toPx()
            val baseY = size.height / 2f + maxH / 2f
            val bars = 18
            val gap = 2.dp.toPx()
            val skew = 3.dp.toPx()
            val barW = ((trackW - skew - gap * (bars - 1)) / bars).coerceAtLeast(1f)
            val activeX = padX + trackW * fraction
            val railY = baseY + 3.dp.toPx()
            drawLine(inactive, Offset(padX, railY), Offset(padX + trackW, railY), 1.dp.toPx())
            drawLine(ink.cyan.copy(alpha = 0.8f), Offset(padX, railY), Offset(activeX, railY), 1.dp.toPx())
            for (i in 0 until bars) {
                val p = i / (bars - 1f)
                val bh = maxH * (0.35f + 0.65f * p)
                val x = padX + i * (barW + gap)
                val on = x + (barW + skew) / 2f <= activeX
                val color = if (on) lerp(ink.cyan, ink.magenta, p * t.chroma * 0.85f) else inactive
                drawPath(parallelogram(x, baseY - bh, barW, bh, skew * bh / maxH), color)
            }

            val thumbH = 28.dp.toPx()
            val thumbX = (size.width - thumbPx) * fraction
            translate(left = thumbX, top = (size.height - thumbH) / 2f) {
                drawHudFrame(
                    w = thumbPx,
                    h = thumbH,
                    fill = s.surfaceContainerLowest,
                    rim = ink.cyan,
                    cutPx = t.cut(5f).toPx(),
                    asymmetric = true,
                    rimPx = t.rim(1.4f).toPx(),
                    glow = glow,
                )
                drawLine(laser, Offset(thumbPx / 2f, thumbH * 0.28f), Offset(thumbPx / 2f, thumbH * 0.72f), 2.dp.toPx())
            }
        }
    }
}

/** Laser-rail slide-to-confirm: charge trail behind a chamfered thumb and a dashed rail ahead of it. */
@Composable
internal fun CyberSlideToConfirm(
    label: String,
    confirmedLabel: String,
    confirmed: Boolean,
    onConfirm: () -> Unit,
    modifier: Modifier,
    enabled: Boolean,
) {
    val design = LocalDesign.current
    val t = design.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val reduced = isReducedMotion()
    val haptics = rememberHaptics()
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val latestOnConfirm by rememberUpdatedState(onConfirm)

    val progress = remember { Animatable(if (confirmed) 1f else 0f) }
    val flash = remember { Animatable(0f) }
    var trackWidthPx by remember { mutableFloatStateOf(1f) }
    val thumbSize = 44.dp
    val padDp = 5.dp
    val thumbPx = with(density) { thumbSize.toPx() }
    val padPx = with(density) { padDp.toPx() }

    LaunchedEffect(confirmed) {
        progress.animateTo(if (confirmed) 1f else 0f, design.motion.fastSpatialSpec())
        if (confirmed && !reduced) {
            flash.snapTo(1f)
            flash.animateTo(0f, tween(durationMillis = 260, easing = LinearEasing))
        }
    }

    val accent by animateColorAsState(
        targetValue = if (confirmed) tones.success.base else s.primary,
        label = "cyber.slide.accent",
    )
    val cut = t.cut(10f)
    val glow = ink.glow(t)

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(54.dp)
            .alpha(if (enabled) 1f else 0.5f)
            .hudFrame(
                fill = if (confirmed) tones.success.subtle else s.surfaceContainerLow,
                rim = accent.copy(alpha = 0.55f),
                cut = cut,
                asymmetric = true,
                rimWidth = t.rim(),
                glow = glow * 0.6f,
                tickA = ink.cyanTick(t),
                tickB = ink.magentaTick(t),
                tickLen = 10.dp,
            )
            .drawBehind {
                val w = size.width
                val h = size.height
                val p = progress.value.coerceIn(0f, 1f)
                val body = cyberChamferPath(w, h, cut.toPx(), asymmetric = true)
                val headX = padPx + thumbPx / 2f + p * trackWidthPx
                if (p > 0.01f) {
                    clipPath(body) {
                        drawRect(
                            Brush.horizontalGradient(
                                listOf(accent.copy(alpha = 0.04f), accent.copy(alpha = 0.24f)),
                                startX = 0f,
                                endX = headX,
                            ),
                            topLeft = Offset.Zero,
                            size = Size(headX, h),
                        )
                    }
                }
                val railY = h - 9.dp.toPx()
                val railStart = headX + thumbPx / 2f + 6.dp.toPx()
                val railEnd = w - 18.dp.toPx()
                if (!confirmed && railEnd > railStart) {
                    drawLine(
                        accent.copy(alpha = 0.5f * (1f - p)),
                        Offset(railStart, railY),
                        Offset(railEnd, railY),
                        1.dp.toPx(),
                        pathEffect = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx())),
                    )
                    drawPath(diamondPath(railEnd + 4.dp.toPx(), railY, 2.5.dp.toPx()), ink.magentaTick(t))
                }
                val f = flash.value
                if (f > 0.02f) drawPath(body, accent.copy(alpha = 0.35f * f))
            }
            .onSizeChanged { trackWidthPx = (it.width - thumbPx - padPx * 2f).coerceAtLeast(1f) },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = if (confirmed) confirmedLabel else label,
            style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.Bold, letterSpacing = 1.sp),
            color = if (confirmed) tones.success.onSubtle else s.onSurfaceVariant,
            maxLines = 1,
        )

        Box(
            modifier = Modifier
                .align(Alignment.CenterStart)
                .padding(padDp)
                .offset { IntOffset((progress.value * trackWidthPx).roundToInt(), 0) }
                .size(thumbSize)
                .hudFrame(
                    fill = accent,
                    rim = ink.edge(accent),
                    cut = t.cut(7f),
                    asymmetric = true,
                    rimWidth = t.rim(),
                    glow = glow,
                    tickA = HighlightTick,
                    tickB = ink.magentaTick(t),
                    tickLen = 6.dp,
                )
                .pointerInput(enabled, confirmed) {
                    if (!enabled || confirmed) return@pointerInput
                    detectHorizontalDragGestures(
                        onDragEnd = {
                            scope.launch {
                                if (progress.value >= 0.82f) {
                                    haptics.confirm()
                                    progress.animateTo(1f, design.motion.fastSpatialSpec())
                                    if (!reduced) {
                                        flash.snapTo(1f)
                                        flash.animateTo(0f, tween(durationMillis = 260, easing = LinearEasing))
                                    }
                                    latestOnConfirm()
                                } else {
                                    progress.animateTo(0f, design.motion.defaultSpatialSpec())
                                }
                            }
                        },
                        onDragCancel = {
                            scope.launch { progress.animateTo(0f, design.motion.defaultSpatialSpec()) }
                        },
                    ) { _, drag ->
                        scope.launch {
                            progress.snapTo((progress.value + drag / trackWidthPx).coerceIn(0f, 1f))
                        }
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = if (confirmed) CyberpunkIcons.Check else CyberpunkIcons.Arrow,
                contentDescription = null,
                modifier = Modifier.size(20.dp),
                tint = when {
                    !confirmed -> s.onPrimary
                    ink.dark -> s.surface
                    else -> Color.White
                },
            )
        }
    }
}

// endregion

// region Progress & segmented

/**
 * Voltage-cell progress: 45° parallelogram cells fill a chamfered housing left to right, the
 * leading edge glows, the threshold is a crisp ink tick and the marker a magenta laser line.
 */
@Composable
internal fun CyberProgressTrack(
    progress: Float,
    color: Color,
    modifier: Modifier,
    height: Dp,
    trackColor: Color,
    haloColor: Color,
    threshold: Float?,
    marker: Float?,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    val clamped = progress.coerceIn(0f, 1f)
    val barHeight = (height + 4.dp).coerceAtLeast(10.dp)
    val extra = if (threshold != null || marker != null) 8.dp else 0.dp
    val rimColor = s.onSurface.copy(alpha = if (ink.dark) 0.22f else 0.18f)
    val edgeColor = lerp(color, Color.White, if (ink.dark) 0.55f else 0.25f)
    val tick = s.onSurface
    val laser = ink.magenta
    val glow = ink.glow(t)

    Canvas(modifier.fillMaxWidth().height(barHeight + extra)) {
        val w = size.width
        if (w < 8f) return@Canvas
        val barH = barHeight.toPx()
        val barTop = (size.height - barH) / 2f
        val rimPx = 1.dp.toPx()
        val pad = rimPx + 1.5.dp.toPx()
        val cut = barH * 0.5f * (t.bevel / DEFAULT_BEVEL).coerceIn(0f, 1f)
        val inX0 = pad
        val inW = w - pad * 2f

        translate(top = barTop) {
            drawPath(cyberChamferPath(w, barH, cut), trackColor.copy(alpha = trackColor.alpha * 0.45f))
            val cellH = barH - pad * 2f
            if (inW > 4f && cellH > 1f) {
                val fillX = inX0 + inW * clamped
                clipPath(cyberChamferPath(w, barH, cut, inset = pad)) {
                    val gap = 2.dp.toPx()
                    val skew = cellH
                    val cellW = maxOf(cellH * 0.9f, 5.dp.toPx())
                    val pitch = cellW + gap
                    val count = (ceil(inW / pitch).toInt() + 1).coerceIn(1, 120)
                    val off = Path()
                    val on = Path()
                    var partial: Path? = null
                    var partialCover = 0f
                    for (i in 0 until count) {
                        val centre = inX0 + i * pitch + cellW / 2f
                        val cover = when {
                            clamped >= 0.999f -> 1f
                            clamped <= 0.001f -> 0f
                            else -> ((fillX - (centre - pitch / 2f)) / pitch).coerceIn(0f, 1f)
                        }
                        val cell = parallelogram(inX0 - skew / 2f + i * pitch, pad, cellW, cellH, skew)
                        when {
                            cover >= 0.999f -> on.addPath(cell)
                            cover <= 0.001f -> off.addPath(cell)
                            else -> {
                                off.addPath(cell)
                                partial = cell
                                partialCover = cover
                            }
                        }
                    }
                    drawPath(off, trackColor)
                    drawPath(on, color)
                    partial?.let { drawPath(it, color.copy(alpha = color.alpha * partialCover)) }
                    if (clamped > 0.001f && clamped < 0.999f) {
                        val glowW = 14.dp.toPx()
                        if (glow > 0.01f) {
                            drawRect(
                                Brush.horizontalGradient(
                                    listOf(Color.Transparent, color.copy(alpha = 0.55f * glow)),
                                    startX = fillX - glowW,
                                    endX = fillX,
                                ),
                                topLeft = Offset(fillX - glowW, 0f),
                                size = Size(glowW, barH),
                            )
                        }
                        drawLine(edgeColor, Offset(fillX, pad), Offset(fillX, barH - pad), 1.5.dp.toPx())
                    }
                }
            }
            drawPath(
                cyberChamferPath(w, barH, cut, inset = rimPx / 2f),
                rimColor,
                style = Stroke(width = rimPx, join = StrokeJoin.Miter),
            )
        }

        threshold?.let { th ->
            val half = 3.dp.toPx()
            val x = (inX0 + inW * th.coerceIn(0f, 1f)).coerceIn(half, maxOf(half, w - half))
            drawRect(haloColor, topLeft = Offset(x - half, 0f), size = Size(half * 2f, size.height))
            drawLine(tick.copy(alpha = 0.85f), Offset(x, 1.dp.toPx()), Offset(x, size.height - 1.dp.toPx()), 1.5.dp.toPx())
            drawPath(diamondPath(x, 2.5.dp.toPx(), 2.5.dp.toPx()), tick)
        }

        marker?.let { m ->
            val half = 3.dp.toPx()
            val x = (inX0 + inW * m.coerceIn(0f, 1f)).coerceIn(half, maxOf(half, w - half))
            if (glow > 0.01f) {
                drawRect(laser.copy(alpha = 0.22f * glow), topLeft = Offset(x - half, 0f), size = Size(half * 2f, size.height))
            }
            drawLine(laser, Offset(x, 0f), Offset(x, size.height), 2.dp.toPx())
            val capY = 0.75.dp.toPx()
            drawLine(laser, Offset(x - half, capY), Offset(x + half, capY), 1.5.dp.toPx())
            drawLine(laser, Offset(x - half, size.height - capY), Offset(x + half, size.height - capY), 1.5.dp.toPx())
        }
    }
}

@Composable
internal fun CyberSegmentedChrome(
    modifier: Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    // TopStart is load-bearing: ConnectedChoice offsets the pill from the first segment's origin.
    Box(
        modifier = modifier
            .hudFrame(
                fill = s.surfaceContainerLow,
                rim = s.primary.copy(alpha = 0.35f),
                cut = t.cut(8f),
                asymmetric = true,
                rimWidth = t.rim(),
                glow = ink.glow(t) * 0.3f,
                tickA = ink.cyanTick(t),
                tickB = ink.magentaTick(t),
                tickLen = 8.dp,
            )
            .padding(3.dp),
        contentAlignment = Alignment.TopStart,
        content = content,
    )
}

@Composable
internal fun CyberSegmentedPill(
    modifier: Modifier,
    fill: Color,
    borderColor: Color?,
) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val rim = borderColor ?: ink.edge(ink.cyan)
    val bracket = ink.magentaTick(t)
    val cut = t.cut(6f)
    Box(
        modifier
            .hudFrame(fill = fill, rim = rim, cut = cut, asymmetric = false, rimWidth = t.rim(), glow = ink.glow(t) * 0.8f)
            .drawBehind {
                if (bracket.alpha <= ALPHA_EPS) return@drawBehind
                val inset = maxOf(cut.toPx() * 0.5f, 4.dp.toPx())
                val armX = 3.dp.toPx()
                val top = size.height * 0.28f
                val bottom = size.height * 0.72f
                val stroke = 1.5.dp.toPx()
                val left = Path().apply {
                    moveTo(inset + armX, top)
                    lineTo(inset, top)
                    lineTo(inset, bottom)
                    lineTo(inset + armX, bottom)
                }
                val right = Path().apply {
                    moveTo(size.width - inset - armX, top)
                    lineTo(size.width - inset, top)
                    lineTo(size.width - inset, bottom)
                    lineTo(size.width - inset - armX, bottom)
                }
                val style = Stroke(width = stroke, join = StrokeJoin.Miter)
                drawPath(left, bracket, style = style)
                drawPath(right, bracket, style = style)
            },
    )
}

// endregion

// region Icons & nav

/** Icon with a faint cyan (up-left) and magenta (down-right) chromatic ghost behind opaque tints. */
@Composable
internal fun CyberGlowIcon(icon: ImageVector, contentDescription: String?, modifier: Modifier, tint: Color) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val strength = if (tint.alpha > 0.85f) (if (ink.dark) 0.42f else 0.26f) else 0f
    val cyanGhost = ink.cyan.copy(alpha = strength * t.glow)
    val magentaGhost = ink.magenta.copy(alpha = strength * t.chroma)
    Box(modifier, propagateMinConstraints = true) {
        if (cyanGhost.alpha > 0.01f) {
            Icon(
                icon,
                contentDescription = null,
                modifier = Modifier.matchParentSize().offset {
                    val px = 0.8.dp.roundToPx().coerceAtLeast(1)
                    IntOffset(-px, -px)
                },
                tint = cyanGhost,
            )
        }
        if (magentaGhost.alpha > 0.01f) {
            Icon(
                icon,
                contentDescription = null,
                modifier = Modifier.matchParentSize().offset {
                    val px = 0.8.dp.roundToPx().coerceAtLeast(1)
                    IntOffset(px, px)
                },
                tint = magentaGhost,
            )
        }
        Icon(icon, contentDescription, Modifier, tint = tint)
    }
}

/** Floating chamfered cyber-deck: glowing top rail, corner brackets and a neon under-bar on the active tab. */
@Composable
internal fun CyberDeckNavBar(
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
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val s = MaterialTheme.colorScheme
    val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)
    val cut = t.cut(12f)
    val glow = ink.glow(t)
    val rail = ink.cyan
    val indicatorFill = if (ink.dark) s.primary.copy(alpha = 0.14f) else s.primaryContainer
    val indicatorRim = s.primary.copy(alpha = 0.65f)
    val underBar = s.primary
    val notch = ink.magentaTick(t)
    val activeTint = if (ink.dark) s.primary else s.onPrimaryContainer
    val inactiveTint = s.onSurfaceVariant
    val latestPosition by rememberUpdatedState(position)
    val latestLift by rememberUpdatedState(lift)
    val latestVelocity by rememberUpdatedState(dragVelocity)

    Box(
        modifier = modifier
            .padding(horizontal = 12.dp)
            .widthIn(max = maxWidth)
            .fillMaxWidth()
            .height(FloatingNavBarHeight)
            .hudFrame(
                fill = s.surfaceContainerLow.copy(alpha = 0.96f),
                rim = s.primary.copy(alpha = 0.4f),
                cut = cut,
                asymmetric = true,
                rimWidth = t.rim(),
                glow = glow * 0.7f,
                tickA = ink.cyanTick(t),
                tickB = ink.magentaTick(t),
                tickLen = 14.dp,
                sheen = ink.sheen(t),
            )
            .drawBehind {
                val major = majorCut(size.width, size.height, cut.toPx())
                val minor = minorCut(major, asymmetric = true)
                val y = 0.75.dp.toPx()
                val x0 = minor + 6.dp.toPx()
                val x1 = size.width - major - 6.dp.toPx()
                if (x1 > x0) {
                    if (glow > 0.01f) drawLine(rail.copy(alpha = 0.3f * glow), Offset(x0, y), Offset(x1, y), 5.dp.toPx())
                    drawLine(
                        Brush.horizontalGradient(
                            listOf(rail.copy(alpha = 0.2f), rail, rail.copy(alpha = 0.2f)),
                            startX = x0,
                            endX = x1,
                        ),
                        Offset(x0, y),
                        Offset(x1, y),
                        1.5.dp.toPx(),
                    )
                }
            }
            .then(trackModifier),
    ) {
        Box(
            Modifier
                .fillMaxSize()
                .drawBehind {
                    val count = tabs.size
                    val pad = FloatingNavBarPad.toPx()
                    val trackW = (size.width - pad * 2f).coerceAtLeast(1f)
                    val trackH = (size.height - pad * 2f).coerceAtLeast(1f)
                    val pos = latestPosition().coerceIn(0f, (count - 1).toFloat())
                    val slotW = trackW / count
                    val liftNow = latestLift()
                    val frac = abs(pos - pos.roundToInt()) * 2f
                    val speedStretch = (abs(latestVelocity()) * 2.2f).coerceIn(0f, 1f)
                    val stretch = maxOf(frac * 0.08f, speedStretch * 0.10f) + liftNow * 0.04f
                    val blockW = (slotW * (1f + stretch)).coerceAtMost(trackW)
                    val centerX = pad + (pos + 0.5f) * slotW
                    val maxLeft = (size.width - pad - blockW).coerceAtLeast(pad)
                    val left = (centerX - blockW * 0.5f).coerceIn(pad, maxLeft)
                    val top = pad - liftNow * 2.dp.toPx()

                    translate(left = left, top = top) {
                        drawHudFrame(
                            w = blockW,
                            h = trackH,
                            fill = indicatorFill,
                            rim = indicatorRim,
                            cutPx = t.cut(8f).toPx(),
                            asymmetric = true,
                            rimPx = 1.dp.toPx(),
                            glow = glow * 0.6f,
                        )
                        val barW = blockW * 0.42f
                        val barH = 3.dp.toPx()
                        val bx = (blockW - barW - barH) / 2f
                        val by = trackH - barH - 2.dp.toPx()
                        if (glow > 0.01f) {
                            val bleed = 2.dp.toPx()
                            drawRect(
                                underBar.copy(alpha = 0.28f * glow),
                                topLeft = Offset(bx - bleed, by - bleed),
                                size = Size(barW + barH + bleed * 2f, barH + bleed * 2f),
                            )
                        }
                        drawPath(parallelogram(bx, by, barW, barH, barH), underBar)
                        val notchW = 6.dp.toPx()
                        drawRect(notch, topLeft = Offset(bx + (barW + barH - notchW) / 2f, by), size = Size(notchW, barH))
                    }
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

// endregion
