package vitapmate.themes.retropixel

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
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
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
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.translate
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowRight
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.ui.AppPalette
import vitapmate.ui.AppTheme
import vitapmate.ui.ButtonSize
import vitapmate.ui.Feature
import vitapmate.ui.FloatingNavBarHeight
import vitapmate.ui.FloatingNavBarPad
import vitapmate.ui.Tone
import vitapmate.ui.rememberHaptics
import vitapmate.ui.system.ActionPhase
import vitapmate.ui.system.AtmosphereRenderer
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.ButtonKind
import vitapmate.ui.system.ControlRenderer
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.DesignPreset
import vitapmate.ui.system.FONT_MONO
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.MOTION_SNAPPY
import vitapmate.ui.system.NavBarRenderer
import vitapmate.ui.system.PreviewKind
import vitapmate.ui.system.ResolvedDesign
import vitapmate.ui.system.SharedNavItem
import vitapmate.ui.system.SurfaceRenderer
import vitapmate.ui.system.SurfaceRole
import vitapmate.ui.system.ThemePack
import vitapmate.ui.system.ThemePalette
import vitapmate.ui.system.ThemeParam
import vitapmate.ui.system.isReducedMotion
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.roundToInt

private const val RETRO_PIXEL_ID = "retro_pixel"
private const val PIXEL_DOCK_ID = "pixel_dock"
private const val PIXEL_GRID_ID = "pixel_grid"
private const val PIXEL16_PALETTE_ID = "pixel16"

private const val PARAM_NOTCH = "retro.notch"
private const val PARAM_SHADOW = "retro.shadow"
private const val PARAM_BEVEL = "retro.bevel"

private val RetroPixelParams = listOf(
    ThemeParam(key = PARAM_NOTCH, label = "Pixel corner step", default = 0.5f, min = 0f, max = 1f),
    ThemeParam(key = PARAM_SHADOW, label = "Hard shadow offset", default = 0.6f, min = 0f, max = 1f),
    ThemeParam(key = PARAM_BEVEL, label = "Inner bevel strength", default = 0.7f, min = 0f, max = 1f),
)

/**
 * 8/16-bit retro pixel art theme pack: stepped pixel-notched frames, tactile press-down bevel
 * controls, floating pixel dock, CRT scanline grid, and curated 16-bit cartridge palette.
 */
object RetroPixelPack : ThemePack {
    override val id = RETRO_PIXEL_ID

    override val preset = DesignPreset(
        id = RETRO_PIXEL_ID,
        label = "Retro Pixel",
        tagline = "Stepped pixel frames, bevels & 16-bit charm",
        badge = "8-Bit",
        config = DesignConfig(
            presetId = RETRO_PIXEL_ID,
            surfaceId = RETRO_PIXEL_ID,
            controlsId = RETRO_PIXEL_ID,
            navBarId = PIXEL_DOCK_ID,
            atmosphereId = PIXEL_GRID_ID,
            paletteId = PIXEL16_PALETTE_ID,
            fontId = FONT_MONO,
            motionId = MOTION_SNAPPY,
            cornerScale = 0f,
            borderScale = 1.25f,
            shadowScale = 1.2f,
            atmosphereIntensity = 0.5f,
            params = mapOf(
                PARAM_NOTCH to 0.5f,
                PARAM_SHADOW to 0.6f,
                PARAM_BEVEL to 0.7f,
            ),
        ),
        previewPrimary = Color(0xFF3B5DC9),
        previewSurface = Color(0xFFF4F1DE),
        previewAccent = Color(0xFFE07A5F),
        previewKind = PreviewKind.Pixel,
    )

    override val surfaces = listOf(RetroPixelSurfaceRenderer)
    override val controls = listOf(RetroPixelControlRenderer)
    override val navBars = listOf(PixelDockNavBarRenderer)
    override val atmospheres = listOf(PixelGridAtmosphere)
    override val palettes = listOf(Pixel16Palette)
}

private val Pixel16Palette = ThemePalette(
    id = PIXEL16_PALETTE_ID,
    label = "16-Bit Cartridge",
    primarySwatch = Color(0xFF2E4EC4),
    accentSwatch = Color(0xFFD95763),
    surfaceSwatch = Color(0xFFF6F2E2),
    resolve = ::resolvePixel16Palette,
)

private fun resolvePixel16Palette(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val scheme = if (!dark) {
        lightColorScheme(
            primary = Color(0xFF2E4EC4),
            onPrimary = Color(0xFFFFFDF4),
            primaryContainer = Color(0xFFD6E0FF),
            onPrimaryContainer = Color(0xFF0E1F5C),
            inversePrimary = Color(0xFF8FB8FF),
            secondary = Color(0xFF4B567A),
            onSecondary = Color(0xFFFFFDF4),
            secondaryContainer = Color(0xFFE4DCBE),
            onSecondaryContainer = Color(0xFF1B1B26),
            tertiary = Color(0xFFD95763),
            onTertiary = Color(0xFFFFFDF4),
            tertiaryContainer = Color(0xFFFFDADE),
            onTertiaryContainer = Color(0xFF54101A),
            background = Color(0xFFEFE8D2),
            onBackground = Color(0xFF1B1B26),
            surface = Color(0xFFEFE8D2),
            onSurface = Color(0xFF1B1B26),
            surfaceVariant = Color(0xFFE5DEC4),
            onSurfaceVariant = Color(0xFF49485A),
            surfaceTint = Color(0xFF2E4EC4),
            inverseSurface = Color(0xFF1E2034),
            inverseOnSurface = Color(0xFFF6F2E2),
            error = Color(0xFFC82838),
            onError = Color(0xFFFFFDF4),
            errorContainer = Color(0xFFFFDAD8),
            onErrorContainer = Color(0xFF490610),
            outline = Color(0xFF39384A),
            outlineVariant = Color(0xFFC2BA9D),
            scrim = Color(0xFF141522),
            surfaceBright = Color(0xFFFFFDF4),
            surfaceDim = Color(0xFFDFD7BC),
            surfaceContainerLowest = Color(0xFFFFFDF4),
            surfaceContainerLow = Color(0xFFF8F3E2),
            surfaceContainer = Color(0xFFECE5CE),
            surfaceContainerHigh = Color(0xFFE4DCC1),
            surfaceContainerHighest = Color(0xFFDAD1B2),
        )
    } else {
        val bg = if (pureBlack) Color.Black else Color(0xFF141522)
        val lowest = if (pureBlack) Color.Black else Color(0xFF0E0F1A)
        val card = if (pureBlack) Color(0xFF141728) else Color(0xFF1E2034)
        val mid = if (pureBlack) Color(0xFF1B1F35) else Color(0xFF24273F)
        val high = if (pureBlack) Color(0xFF232844) else Color(0xFF2C304D)
        val highest = if (pureBlack) Color(0xFF2C3254) else Color(0xFF363B5E)
        darkColorScheme(
            primary = Color(0xFF5EC2F2),
            onPrimary = Color(0xFF0A1926),
            primaryContainer = Color(0xFF1A3A54),
            onPrimaryContainer = Color(0xFFCBEFFF),
            inversePrimary = Color(0xFF2E4EC4),
            secondary = Color(0xFFA7B4DE),
            onSecondary = Color(0xFF141828),
            secondaryContainer = Color(0xFF272B44),
            onSecondaryContainer = Color(0xFFE3E7FA),
            tertiary = Color(0xFFF4B41B),
            onTertiary = Color(0xFF261900),
            tertiaryContainer = Color(0xFF4F3804),
            onTertiaryContainer = Color(0xFFFFE59E),
            background = bg,
            onBackground = Color(0xFFF0F2FF),
            surface = bg,
            onSurface = Color(0xFFF0F2FF),
            surfaceVariant = Color(0xFF292C45),
            onSurfaceVariant = Color(0xFFB3B8D4),
            surfaceTint = Color(0xFF5EC2F2),
            inverseSurface = Color(0xFFF6F2E2),
            inverseOnSurface = Color(0xFF1B1B26),
            error = Color(0xFFFF6E7A),
            onError = Color(0xFF3D000A),
            errorContainer = Color(0xFF6E1420),
            onErrorContainer = Color(0xFFFFDAD8),
            outline = Color(0xFF6B74A3),
            outlineVariant = Color(0xFF363A59),
            scrim = Color.Black,
            surfaceBright = Color(0xFF3A4066),
            surfaceDim = lowest,
            surfaceContainerLowest = lowest,
            surfaceContainerLow = card,
            surfaceContainer = mid,
            surfaceContainerHigh = high,
            surfaceContainerHighest = highest,
        )
    }

    val accentTone = if (!dark) {
        Tone(
            base = scheme.primary,
            subtle = Color(0xFFE7ECFF),
            onSubtle = scheme.onPrimaryContainer,
        )
    } else {
        Tone(
            base = scheme.primary,
            subtle = Color(0xFF172D42),
            onSubtle = scheme.onPrimaryContainer,
        )
    }
    return scheme to AppPalette.fromSeed(scheme, dark, accentTone, scheme.primary)
}

private data class PixelMetrics(
    val stepDp: Dp,
    val borderDp: Dp,
    val shadowDp: Dp,
    val bevelStrength: Float,
)

private fun ResolvedDesign.pixelMetrics(
    baseStep: Float = 5f,
    baseBorder: Float = 1.8f,
    baseShadow: Float = 4f,
): PixelMetrics {
    val notch = param(PARAM_NOTCH, 0.5f)
    val shadow = param(PARAM_SHADOW, 0.6f)
    val bevel = param(PARAM_BEVEL, 0.7f)
    return PixelMetrics(
        stepDp = (baseStep * notch).coerceIn(0f, 8f).dp,
        borderDp = (baseBorder * config.borderScale).coerceIn(0f, 4f).dp,
        shadowDp = (baseShadow * shadow * config.shadowScale).coerceIn(0f, 8f).dp,
        bevelStrength = bevel,
    )
}

internal fun pixelInkBorder(scheme: ColorScheme, dark: Boolean): Color =
    if (dark) lerp(scheme.outline, scheme.onSurface, 0.18f) else lerp(scheme.onSurface, scheme.outline, 0.28f)

private fun pixelHardShadow(scheme: ColorScheme, dark: Boolean): Color = when {
    !dark -> scheme.onSurface.copy(alpha = 0.84f)
    // Pure black OLED surface needs a subtle colored shadow so the retro depth stays legible.
    scheme.background.luminance() < 0.005f -> scheme.primary.copy(alpha = 0.34f)
    else -> Color.Black.copy(alpha = 0.88f)
}

private fun pixelHighlight(dark: Boolean, intense: Boolean = false): Color = when {
    intense -> Color.White.copy(alpha = if (dark) 0.30f else 0.42f)
    dark -> Color.White.copy(alpha = 0.14f)
    else -> Color.White.copy(alpha = 0.80f)
}

private fun pixelShade(dark: Boolean, bevel: Float): Color =
    Color.Black.copy(alpha = ((if (dark) 0.36f else 0.14f) * bevel).coerceIn(0f, 0.45f))

private fun surfaceNotchBase(role: SurfaceRole): Float = when (role) {
    SurfaceRole.TopBar -> 0f
    SurfaceRole.Card, SurfaceRole.Dialog, SurfaceRole.Sheet -> 5f
    SurfaceRole.Tile, SurfaceRole.TilePrimary, SurfaceRole.Panel, SurfaceRole.Toast -> 4f
    SurfaceRole.Chip, SurfaceRole.Input -> 3f
}

object RetroPixelSurfaceRenderer : SurfaceRenderer {
    override val id = RETRO_PIXEL_ID
    override val label = "Retro Pixel"
    override val params = RetroPixelParams

    @Composable
    override fun containerShape(role: SurfaceRole, fallback: Shape): Shape {
        val notch = LocalDesign.current.param(PARAM_NOTCH, 0.5f)
        val step = (surfaceNotchBase(role) * notch).coerceIn(0f, 8f).dp
        return remember(step) { PixelNotchShape(step) }
    }

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape = when (role) {
        BadgeRole.Hero, BadgeRole.Status, BadgeRole.Watermark -> remember { PixelOctagonShape(5.dp) }
        BadgeRole.Icon, BadgeRole.Avatar -> remember { PixelNotchShape(3.dp) }
    }

    @Composable
    override fun Badge(
        role: BadgeRole,
        fill: Color,
        modifier: Modifier,
        variant: Int,
        borderColor: Color?,
        content: @Composable BoxScope.() -> Unit,
    ) = RetroBadgeImpl(role, fill, modifier, borderColor, content)

    @Composable
    override fun TopBarDecoration(modifier: Modifier) = PixelTopBarRule(modifier)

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
        val dark = scheme.surface.luminance() < 0.5f
        val design = LocalDesign.current

        val baseStep = surfaceNotchBase(role)
        val baseShadow = when (role) {
            SurfaceRole.TopBar -> 0f
            SurfaceRole.Input -> 1.8f
            SurfaceRole.Panel -> 2.8f
            SurfaceRole.Chip -> 2.5f
            SurfaceRole.Dialog, SurfaceRole.Sheet, SurfaceRole.Toast -> 5.2f
            else -> 4.0f
        }
        val metrics = design.pixelMetrics(baseStep = baseStep, baseBorder = 1.75f, baseShadow = baseShadow)
        val interaction = remember { MutableInteractionSource() }
        val pressed by interaction.collectIsPressedAsState()
        val activePress = onClick != null && pressed
        val shiftPx = with(LocalDensity.current) { if (activePress) metrics.shadowDp.toPx() else 0f }

        val resolvedBorder = borderColor ?: when (role) {
            SurfaceRole.Panel, SurfaceRole.Input -> pixelInkBorder(scheme, dark).copy(alpha = 0.72f)
            SurfaceRole.TilePrimary -> lerp(pixelInkBorder(scheme, dark), scheme.primary, 0.3f)
            else -> pixelInkBorder(scheme, dark)
        }
        val intenseHighlight = role == SurfaceRole.TilePrimary
        val m = modifier
            .graphicsLayer {
                translationX = shiftPx
                translationY = shiftPx
            }
            .pixelFrame(
                fill = fill,
                borderColor = resolvedBorder,
                shadowColor = pixelHardShadow(scheme, dark),
                highlightColor = pixelHighlight(dark, intense = intenseHighlight),
                stepDp = metrics.stepDp,
                borderDp = metrics.borderDp,
                shadowOffsetDp = metrics.shadowDp,
                pressed = activePress,
                shadeColor = pixelShade(dark, metrics.bevelStrength),
                bevelStrength = metrics.bevelStrength,
            )
            .then(
                if (onClick != null) {
                    Modifier.clickable(
                        interactionSource = interaction,
                        indication = null,
                        role = Role.Button,
                        onClick = onClick,
                    )
                } else {
                    Modifier
                },
            )
            .padding(padding)
        Box(m, content = content)
    }
}

@Composable
private fun RetroBadgeImpl(
    role: BadgeRole,
    fill: Color,
    modifier: Modifier,
    borderColor: Color?,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    val design = LocalDesign.current
    val bevelStrength = if (role == BadgeRole.Watermark) 0f else design.param(PARAM_BEVEL, 0.7f)
    val octagon = role == BadgeRole.Hero || role == BadgeRole.Status || role == BadgeRole.Watermark
    val stepDp = if (octagon) 5.dp else 3.dp
    val borderDp = if (role == BadgeRole.Watermark && borderColor == null) 0.dp else 2.dp
    val shadowDp = when (role) {
        BadgeRole.Icon, BadgeRole.Avatar -> 2.dp
        BadgeRole.Hero, BadgeRole.Status -> 3.dp
        BadgeRole.Watermark -> 0.dp
    }
    val resolvedBorder = borderColor ?: pixelInkBorder(scheme, dark)
    val intenseHighlight = fill.luminance() < 0.45f

    Box(
        modifier = modifier.pixelBadgeFrame(
            fill = fill,
            borderColor = resolvedBorder,
            shadowColor = pixelHardShadow(scheme, dark),
            highlightColor = pixelHighlight(dark, intense = intenseHighlight),
            stepDp = stepDp,
            borderDp = borderDp,
            shadowOffsetDp = shadowDp,
            octagon = octagon,
            shadeColor = pixelShade(dark, bevelStrength),
            bevelStrength = bevelStrength,
        ),
        contentAlignment = Alignment.Center,
        content = content,
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
object RetroPixelControlRenderer : ControlRenderer {
    override val id = RETRO_PIXEL_ID
    override val label = "Pixel Bevel"
    override val params = RetroPixelParams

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
        val dark = scheme.surface.luminance() < 0.5f
        val design = LocalDesign.current
        val enabled = onPress != null
        val metrics = design.pixelMetrics(baseStep = 4f, baseBorder = 1.85f, baseShadow = 3.8f)

        val interaction = remember { MutableInteractionSource() }
        val pressed by interaction.collectIsPressedAsState()
        val isPressed = enabled && pressed

        val ink = pixelInkBorder(scheme, dark)
        val fill: Color
        val fg: Color
        val border: Color
        val shadow: Color
        val highlight: Color
        when (kind) {
            ButtonKind.Primary -> {
                fill = scheme.primary
                fg = scheme.onPrimary
                border = ink
                shadow = pixelHardShadow(scheme, dark)
                highlight = pixelHighlight(dark, intense = true)
            }
            ButtonKind.Tonal -> {
                fill = scheme.primaryContainer
                fg = scheme.onPrimaryContainer
                border = ink
                shadow = pixelHardShadow(scheme, dark)
                highlight = pixelHighlight(dark)
            }
            ButtonKind.Outline -> {
                fill = scheme.surfaceContainerLowest
                fg = scheme.onSurface
                border = ink
                shadow = pixelHardShadow(scheme, dark)
                highlight = pixelHighlight(dark)
            }
            ButtonKind.Ghost -> {
                fill = if (isPressed) scheme.primaryContainer.copy(alpha = 0.55f) else Color.Transparent
                fg = scheme.primary
                border = if (isPressed) scheme.primary else Color.Transparent
                shadow = Color.Transparent
                highlight = Color.Transparent
            }
            ButtonKind.Danger -> {
                fill = scheme.error
                fg = scheme.onError
                border = ink
                shadow = pixelHardShadow(scheme, dark)
                highlight = pixelHighlight(dark, intense = true)
            }
        }

        val effectiveShadow = if (enabled && kind != ButtonKind.Ghost) metrics.shadowDp else 0.dp
        val shiftPx = with(LocalDensity.current) { if (isPressed) effectiveShadow.toPx() else 0f }

        Row(
            modifier = modifier
                .defaultMinSize(minHeight = size.min)
                .alpha(if (enabled) 1f else 0.48f)
                .graphicsLayer {
                    translationX = shiftPx
                    translationY = shiftPx
                }
                .pixelFrame(
                    fill = fill,
                    borderColor = border,
                    shadowColor = shadow,
                    highlightColor = highlight,
                    stepDp = metrics.stepDp,
                    borderDp = if (kind == ButtonKind.Ghost && !isPressed) 0.dp else metrics.borderDp,
                    shadowOffsetDp = effectiveShadow,
                    pressed = isPressed || !enabled,
                    shadeColor = pixelShade(dark, metrics.bevelStrength),
                    bevelStrength = if (kind == ButtonKind.Ghost) 0f else metrics.bevelStrength,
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
            CompositionLocalProvider(
                LocalContentColor provides fg,
                LocalTextStyle provides MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.Bold),
            ) {
                prefix?.let { Icon(it, null, Modifier.size(18.dp)) }
                content()
            }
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
        val scheme = MaterialTheme.colorScheme
        val tones = AppTheme.tones
        val dark = scheme.surface.luminance() < 0.5f
        val design = LocalDesign.current
        val metrics = design.pixelMetrics(baseStep = 4f, baseBorder = 1.85f, baseShadow = 3.8f)

        val enabled = phase == ActionPhase.Idle && onPress != null
        val interaction = remember { MutableInteractionSource() }
        val pressed by interaction.collectIsPressedAsState()
        val isPressed = enabled && pressed

        val fill by animateColorAsState(
            targetValue = when (phase) {
                ActionPhase.Idle -> scheme.primary
                ActionPhase.Busy -> scheme.primaryContainer
                ActionPhase.Done -> tones.success.base
            },
            label = "pixel.action.fill",
        )
        val fg = when (phase) {
            ActionPhase.Idle -> scheme.onPrimary
            ActionPhase.Busy -> scheme.onPrimaryContainer
            ActionPhase.Done -> if (dark) scheme.surface else Color.White
        }
        val label = when (phase) {
            ActionPhase.Idle -> idleLabel
            ActionPhase.Busy -> busyLabel
            ActionPhase.Done -> doneLabel
        }
        val effectiveShadow = if (phase == ActionPhase.Busy || (phase == ActionPhase.Idle && !enabled)) {
            0.dp
        } else {
            metrics.shadowDp
        }
        val shiftPx = with(LocalDensity.current) { if (isPressed) effectiveShadow.toPx() else 0f }

        Row(
            modifier = modifier
                .defaultMinSize(minHeight = size.min)
                .alpha(if (phase == ActionPhase.Idle && onPress == null) 0.48f else 1f)
                .graphicsLayer {
                    translationX = shiftPx
                    translationY = shiftPx
                }
                .pixelFrame(
                    fill = fill,
                    borderColor = pixelInkBorder(scheme, dark),
                    shadowColor = pixelHardShadow(scheme, dark),
                    highlightColor = pixelHighlight(dark, intense = phase != ActionPhase.Busy),
                    stepDp = metrics.stepDp,
                    borderDp = metrics.borderDp,
                    shadowOffsetDp = effectiveShadow,
                    pressed = isPressed || phase == ActionPhase.Busy,
                    shadeColor = pixelShade(dark, metrics.bevelStrength),
                    bevelStrength = metrics.bevelStrength,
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
            CompositionLocalProvider(
                LocalContentColor provides fg,
                LocalTextStyle provides MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.Bold),
            ) {
                when (phase) {
                    ActionPhase.Busy -> PixelBusySquares(color = fg, modifier = Modifier.size(width = 24.dp, height = 10.dp))
                    ActionPhase.Done -> PixelCheckMark(color = fg, modifier = Modifier.size(16.dp))
                    ActionPhase.Idle -> icon?.let { Icon(it, null, Modifier.size(18.dp)) }
                }
                Text(label, maxLines = 1)
            }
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
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.surface.luminance() < 0.5f
        val design = LocalDesign.current
        val enabled = onPress != null
        val metrics = design.pixelMetrics(baseStep = 3.5f, baseBorder = 1.75f, baseShadow = 3.0f)

        val interaction = remember { MutableInteractionSource() }
        val pressed by interaction.collectIsPressedAsState()
        val isPressed = enabled && pressed

        val ink = pixelInkBorder(scheme, dark)
        val fill: Color
        val fg: Color
        val border: Color
        val shadow: Color
        val highlight: Color
        when (kind) {
            IconActionKind.Plain -> {
                fill = if (isPressed) scheme.surfaceContainerHigh else Color.Transparent
                fg = scheme.onSurface
                border = if (isPressed) ink else Color.Transparent
                shadow = Color.Transparent
                highlight = Color.Transparent
            }
            IconActionKind.Tonal -> {
                fill = scheme.secondaryContainer
                fg = scheme.onSecondaryContainer
                border = ink
                shadow = pixelHardShadow(scheme, dark)
                highlight = pixelHighlight(dark)
            }
            IconActionKind.Outline -> {
                fill = scheme.surfaceContainerLowest
                fg = scheme.onSurface
                border = ink
                shadow = pixelHardShadow(scheme, dark)
                highlight = pixelHighlight(dark)
            }
            IconActionKind.Filled -> {
                fill = scheme.primary
                fg = scheme.onPrimary
                border = ink
                shadow = pixelHardShadow(scheme, dark)
                highlight = pixelHighlight(dark, intense = true)
            }
        }

        val effectiveShadow = if (enabled && kind != IconActionKind.Plain) metrics.shadowDp else 0.dp
        val shiftPx = with(LocalDensity.current) { if (isPressed) effectiveShadow.toPx() else 0f }

        Box(
            modifier = modifier
                .size(44.dp)
                .semantics { contentDescription = label }
                .alpha(if (enabled) 1f else 0.45f)
                .graphicsLayer {
                    translationX = shiftPx
                    translationY = shiftPx
                }
                .pixelFrame(
                    fill = fill,
                    borderColor = border,
                    shadowColor = shadow,
                    highlightColor = highlight,
                    stepDp = metrics.stepDp,
                    borderDp = if (kind == IconActionKind.Plain && !isPressed) 0.dp else metrics.borderDp,
                    shadowOffsetDp = effectiveShadow,
                    pressed = isPressed || !enabled,
                    shadeColor = pixelShade(dark, metrics.bevelStrength),
                    bevelStrength = if (kind == IconActionKind.Plain) 0f else metrics.bevelStrength,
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
            CompositionLocalProvider(LocalContentColor provides fg) {
                content()
            }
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
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.surface.luminance() < 0.5f
        val design = LocalDesign.current
        val metrics = design.pixelMetrics(baseStep = 3.2f, baseBorder = 1.65f, baseShadow = 3.0f)

        val interaction = remember { MutableInteractionSource() }
        val pressed by interaction.collectIsPressedAsState()
        val isPressed = enabled && pressed

        val fill = if (selected) scheme.primary else scheme.surfaceContainerLow
        val fg = if (selected) scheme.onPrimary else scheme.onSurface
        val border = if (selected) pixelInkBorder(scheme, dark) else pixelInkBorder(scheme, dark).copy(alpha = 0.65f)
        val shadowDp = if (selected && enabled) metrics.shadowDp else 0.dp
        val shiftPx = with(LocalDensity.current) { if (isPressed && shadowDp > 0.dp) shadowDp.toPx() else 0f }

        Row(
            modifier = modifier
                .defaultMinSize(minHeight = 36.dp)
                .alpha(if (enabled) 1f else 0.45f)
                .graphicsLayer {
                    translationX = shiftPx
                    translationY = shiftPx
                }
                .pixelFrame(
                    fill = fill,
                    borderColor = border,
                    shadowColor = pixelHardShadow(scheme, dark),
                    highlightColor = pixelHighlight(dark, intense = selected),
                    stepDp = metrics.stepDp,
                    borderDp = metrics.borderDp,
                    shadowOffsetDp = shadowDp,
                    pressed = isPressed || !selected,
                    shadeColor = pixelShade(dark, metrics.bevelStrength),
                    bevelStrength = if (selected) metrics.bevelStrength else metrics.bevelStrength * 0.45f,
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
                icon?.let { Icon(it, null, Modifier.size(16.dp)) }
                Text(label, maxLines = 1)
            }
        }
    }

    @Composable
    override fun Switch(
        checked: Boolean,
        onCheckedChange: ((Boolean) -> Unit)?,
        modifier: Modifier,
        enabled: Boolean,
    ) = RetroSwitchImpl(checked, onCheckedChange, modifier, enabled)

    @Composable
    override fun Slider(
        value: Float,
        onValueChange: (Float) -> Unit,
        modifier: Modifier,
        valueRange: ClosedFloatingPointRange<Float>,
        enabled: Boolean,
        onValueChangeFinished: (() -> Unit)?,
    ) = RetroSliderImpl(value, onValueChange, modifier, valueRange, enabled, onValueChangeFinished)

    @Composable
    override fun SlideToConfirm(
        label: String,
        confirmedLabel: String,
        confirmed: Boolean,
        onConfirm: () -> Unit,
        modifier: Modifier,
        enabled: Boolean,
    ) = RetroSlideToConfirmImpl(label, confirmedLabel, confirmed, onConfirm, modifier, enabled)

    @Composable
    override fun ProgressTrack(
        progress: Float,
        color: Color,
        modifier: Modifier,
        height: Dp,
        trackColor: Color,
        haloColor: Color,
        threshold: Float?,
        marker: Float?,
    ) = RetroProgressTrackImpl(progress, color, modifier, height, trackColor, haloColor, threshold, marker)

    @Composable
    override fun SegmentedChrome(
        modifier: Modifier,
        content: @Composable BoxScope.() -> Unit,
    ) = RetroSegmentedChromeImpl(modifier, content)

    @Composable
    override fun SegmentedPill(
        modifier: Modifier,
        fill: Color,
        borderColor: Color?,
    ) = RetroSegmentedPillImpl(modifier, fill, borderColor)

    override fun iconOverride(featureId: String): ImageVector? = PixelIcons.forId(featureId)

    @Composable
    override fun ThemedIcon(
        icon: ImageVector,
        contentDescription: String?,
        modifier: Modifier,
        tint: Color,
    ) = PixelShadowIcon(icon, contentDescription, modifier, tint)
}

@Composable
private fun RetroProgressTrackImpl(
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
    val dark = scheme.surface.luminance() < 0.5f
    val design = LocalDesign.current
    val bevelStrength = design.param(PARAM_BEVEL, 0.7f)
    val ink = pixelInkBorder(scheme, dark)
    val recessColor = lerp(trackColor, ink, if (dark) 0.42f else 0.25f)
    val blockHighlight = pixelHighlight(dark, intense = true)
    val clamped = progress.coerceIn(0f, 1f)
    val barHeight = (height + 4.dp).coerceAtLeast(10.dp)
    val extra = if (threshold != null || marker != null) 8.dp else 0.dp

    Canvas(modifier.fillMaxWidth().height(barHeight + extra)) {
        if (size.width < 4f || size.height < 4f) return@Canvas
        val barH = barHeight.toPx().roundToInt().toFloat()
        val barTop = ((size.height - barH) * 0.5f).roundToInt().toFloat()
        val borderPx = 2.dp.toPx().roundToInt().toFloat().coerceAtLeast(1f)
        val innerW = (size.width - borderPx * 2f).coerceAtLeast(1f)
        val innerH = (barH - borderPx * 2f).coerceAtLeast(2f)

        // Crisp 2dp bordered rectangular housing & dark/track recess for segment gaps.
        drawRect(color = ink, topLeft = Offset(0f, barTop), size = Size(size.width, barH))
        drawRect(color = recessColor, topLeft = Offset(borderPx, barTop + borderPx), size = Size(innerW, innerH))

        // Discrete chunky 8-bit HP/XP pixel blocks separated by 2dp gaps.
        val pad = if (innerH >= 6.dp.toPx()) 1.dp.toPx().roundToInt().toFloat() else 0f
        val blockTop = barTop + borderPx + pad
        val blockH = (innerH - pad * 2f).coerceAtLeast(2f)
        val availW = (innerW - pad * 2f).coerceAtLeast(1f)
        val gapPx = 2.dp.toPx().roundToInt().toFloat().coerceAtLeast(1f)
        val targetPitch = (maxOf(blockH, 7.dp.toPx()) + gapPx).coerceAtLeast(4f)
        val count = (availW / targetPitch).toInt().coerceIn(4, 32)
        val filledCount = when {
            clamped <= 0.005f -> 0
            clamped >= 0.995f -> count
            else -> (clamped * count).roundToInt().coerceIn(1, count)
        }
        val step = (availW + gapPx) / count
        val hiH = maxOf(1f, (blockH * 0.28f).roundToInt().toFloat())
        val hiColor = blockHighlight.copy(alpha = (blockHighlight.alpha * bevelStrength).coerceIn(0f, 1f))

        for (i in 0 until count) {
            val x0 = (borderPx + pad + i * step).roundToInt().toFloat()
            val x1 = (borderPx + pad + (i + 1) * step - gapPx).roundToInt().toFloat()
            val bw = (x1 - x0).coerceAtLeast(1f)
            val active = i < filledCount
            drawRect(
                color = if (active) color else trackColor,
                topLeft = Offset(x0, blockTop),
                size = Size(bw, blockH),
            )
            if (active && bevelStrength > 0.05f && blockH >= 4f) {
                drawRect(
                    color = hiColor,
                    topLeft = Offset(x0, blockTop),
                    size = Size(bw, hiH),
                )
            }
        }

        // Crisp rectangular vertical threshold marker (e.g. 75% attendance line).
        threshold?.let { t ->
            val haloW = 6.dp.toPx().roundToInt().toFloat()
            val lineW = 2.dp.toPx().roundToInt().toFloat().coerceAtLeast(2f)
            val minX = haloW * 0.5f
            val maxX = maxOf(minX, size.width - minX)
            val tx = (borderPx + pad + availW * t.coerceIn(0f, 1f))
                .coerceIn(minX, maxX)
                .roundToInt()
                .toFloat()
            val insetY = 1.dp.toPx().roundToInt().toFloat()
            drawRect(
                color = haloColor,
                topLeft = Offset((tx - haloW * 0.5f).roundToInt().toFloat(), 0f),
                size = Size(haloW, size.height),
            )
            drawRect(
                color = ink,
                topLeft = Offset((tx - lineW * 0.5f).roundToInt().toFloat(), insetY),
                size = Size(lineW, (size.height - insetY * 2f).coerceAtLeast(2f)),
            )
        }

        // Crisp square pixel marker dot (no circles).
        marker?.let { m ->
            val dot = 6.dp.toPx().roundToInt().toFloat()
            val haloPad = 2.dp.toPx().roundToInt().toFloat()
            val halfTotal = dot * 0.5f + haloPad
            val maxX = maxOf(halfTotal, size.width - halfTotal)
            val mx = (borderPx + pad + availW * m.coerceIn(0f, 1f))
                .coerceIn(halfTotal, maxX)
                .roundToInt()
                .toFloat()
            val cy = (size.height * 0.5f).roundToInt().toFloat()
            val outerSize = dot + haloPad * 2f
            drawRect(
                color = haloColor,
                topLeft = Offset((mx - outerSize * 0.5f).roundToInt().toFloat(), (cy - outerSize * 0.5f).roundToInt().toFloat()),
                size = Size(outerSize, outerSize),
            )
            drawRect(
                color = ink,
                topLeft = Offset((mx - dot * 0.5f).roundToInt().toFloat(), (cy - dot * 0.5f).roundToInt().toFloat()),
                size = Size(dot, dot),
            )
        }
    }
}

@Composable
private fun RetroSegmentedChromeImpl(
    modifier: Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    val design = LocalDesign.current
    val metrics = design.pixelMetrics(baseStep = 4f, baseBorder = 1.85f, baseShadow = 3.2f)

    Box(
        modifier = modifier
            .pixelFrame(
                fill = scheme.surfaceContainerLow,
                borderColor = pixelInkBorder(scheme, dark),
                shadowColor = pixelHardShadow(scheme, dark),
                highlightColor = pixelHighlight(dark),
                stepDp = metrics.stepDp,
                borderDp = metrics.borderDp.coerceAtLeast(2.dp),
                shadowOffsetDp = metrics.shadowDp,
                pressed = false,
                shadeColor = pixelShade(dark, metrics.bevelStrength),
                bevelStrength = metrics.bevelStrength * 0.6f,
            )
            .padding(3.dp),
        content = content,
    )
}

@Composable
private fun RetroSegmentedPillImpl(
    modifier: Modifier,
    fill: Color,
    borderColor: Color?,
) {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    val design = LocalDesign.current
    val metrics = design.pixelMetrics(baseStep = 3.2f, baseBorder = 2.0f, baseShadow = 2.0f)
    val resolvedBorder = borderColor ?: pixelInkBorder(scheme, dark)
    val intenseHighlight = fill.luminance() < 0.45f

    Box(
        modifier = modifier.pixelFrame(
            fill = fill,
            borderColor = resolvedBorder,
            shadowColor = pixelHardShadow(scheme, dark).copy(alpha = 0.55f),
            highlightColor = pixelHighlight(dark, intense = intenseHighlight),
            stepDp = metrics.stepDp,
            borderDp = 2.dp,
            shadowOffsetDp = 1.5.dp,
            pressed = false,
            shadeColor = pixelShade(dark, metrics.bevelStrength),
            bevelStrength = metrics.bevelStrength,
        ),
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun RetroSwitchImpl(
    checked: Boolean,
    onCheckedChange: ((Boolean) -> Unit)?,
    modifier: Modifier,
    enabled: Boolean,
) {
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.surface.luminance() < 0.5f
        val design = LocalDesign.current
        val metrics = design.pixelMetrics(baseStep = 2.5f, baseBorder = 1.75f, baseShadow = 2.5f)

        val thumbFraction by animateFloatAsState(
            targetValue = if (checked) 1f else 0f,
            animationSpec = design.motion.fastSpatialSpec(),
            label = "pixel.switch.thumb",
        )
        val trackFill by animateColorAsState(
            targetValue = if (checked) scheme.primary else scheme.surfaceContainerHigh,
            label = "pixel.switch.track",
        )
        val thumbFill = if (checked) scheme.onPrimary else scheme.surfaceContainerLowest
        val checkColor = scheme.primary
        val ink = pixelInkBorder(scheme, dark)
        val shadow = pixelHardShadow(scheme, dark)
        val highlight = pixelHighlight(dark, intense = checked)
        val shade = pixelShade(dark, metrics.bevelStrength)

        val toggleMod = if (onCheckedChange != null) {
            Modifier.toggleable(
                value = checked,
                enabled = enabled,
                role = Role.Switch,
                onValueChange = onCheckedChange,
            )
        } else {
            Modifier
        }

        Canvas(
            modifier = modifier
                .size(width = 54.dp, height = 30.dp)
                .alpha(if (enabled) 1f else 0.45f)
                .then(toggleMod),
        ) {
            val borderPx = metrics.borderDp.toPx()
            val stepPx = metrics.stepDp.toPx()
            val shadowPx = metrics.shadowDp.toPx()

            drawPixelFrame(
                width = size.width,
                height = size.height,
                fill = trackFill,
                borderColor = ink,
                shadowColor = shadow,
                highlightColor = highlight,
                stepPx = stepPx,
                borderPx = borderPx,
                shadowOffsetPx = shadowPx,
                pressed = true,
                shadeColor = shade,
                bevelStrength = metrics.bevelStrength * 0.6f,
            )

            // Subtle OFF/ON pixel indicator pips on the track.
            val pip = 3.dp.toPx().roundToInt().toFloat()
            val pipY = ((size.height - pip) * 0.5f).roundToInt().toFloat()
            if (checked) {
                drawRect(
                    color = scheme.onPrimary.copy(alpha = 0.85f),
                    topLeft = Offset(9.dp.toPx().roundToInt().toFloat(), pipY - pip * 0.5f),
                    size = Size(pip, pip * 2f),
                )
            } else {
                drawRect(
                    color = scheme.onSurfaceVariant.copy(alpha = 0.5f),
                    topLeft = Offset((size.width - 13.dp.toPx()).roundToInt().toFloat(), pipY),
                    size = Size(pip, pip),
                )
            }

            // Blocky square pixel thumb.
            val pad = (borderPx + 2.dp.toPx()).roundToInt().toFloat()
            val thumbSize = (size.height - pad * 2f).coerceAtLeast(10f).roundToInt().toFloat()
            val travel = (size.width - pad * 2f - thumbSize).coerceAtLeast(0f)
            val thumbX = (pad + travel * thumbFraction).roundToInt().toFloat()
            val thumbY = pad

            translate(left = thumbX, top = thumbY) {
                drawPixelFrame(
                    width = thumbSize,
                    height = thumbSize,
                    fill = thumbFill,
                    borderColor = ink,
                    shadowColor = shadow.copy(alpha = 0.45f),
                    highlightColor = Color.White.copy(alpha = 0.85f),
                    stepPx = (stepPx * 0.5f).roundToInt().toFloat(),
                    borderPx = maxOf(1f, (borderPx * 0.85f).roundToInt().toFloat()),
                    shadowOffsetPx = 1.dp.toPx(),
                    pressed = false,
                    shadeColor = shade,
                    bevelStrength = metrics.bevelStrength,
                )

                // Crisp 5x4 pixel checkmark inside the thumb when checked.
                if (thumbFraction > 0.65f) {
                    val u = (thumbSize / 9f).coerceAtLeast(1.5f).roundToInt().toFloat()
                    val ox = ((thumbSize - u * 5f) * 0.5f).roundToInt().toFloat()
                    val oy = ((thumbSize - u * 4f) * 0.5f).roundToInt().toFloat()
                    val checkAlpha = ((thumbFraction - 0.65f) / 0.35f).coerceIn(0f, 1f)
                    val c = checkColor.copy(alpha = checkAlpha)
                    drawRect(c, Offset(ox, oy + u * 2f), Size(u, u))
                    drawRect(c, Offset(ox + u, oy + u * 3f), Size(u, u))
                    drawRect(c, Offset(ox + u * 2f, oy + u * 2f), Size(u, u))
                    drawRect(c, Offset(ox + u * 3f, oy + u), Size(u, u))
                    drawRect(c, Offset(ox + u * 4f, oy), Size(u, u))
                }
            }
        }
    }

@Composable
private fun RetroSliderImpl(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier,
    valueRange: ClosedFloatingPointRange<Float>,
    enabled: Boolean,
    onValueChangeFinished: (() -> Unit)?,
) {
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.surface.luminance() < 0.5f
        val design = LocalDesign.current
        val metrics = design.pixelMetrics(baseStep = 2.5f, baseBorder = 1.75f, baseShadow = 2.5f)

        val span = (valueRange.endInclusive - valueRange.start).coerceAtLeast(1e-6f)
        val fraction = ((value - valueRange.start) / span).coerceIn(0f, 1f)
        val latestOnValueChange by rememberUpdatedState(onValueChange)
        val latestOnFinished by rememberUpdatedState(onValueChangeFinished)
        val latestRange by rememberUpdatedState(valueRange)

        var widthPx by remember { mutableFloatStateOf(1f) }
        val thumbDp = 22.dp
        val thumbPx = with(LocalDensity.current) { thumbDp.toPx() }

        fun dispatchAtX(x: Float) {
            val usable = (widthPx - thumbPx).coerceAtLeast(1f)
            val norm = ((x - thumbPx * 0.5f) / usable).coerceIn(0f, 1f)
            val range = latestRange
            val mapped = range.start + norm * (range.endInclusive - range.start)
            latestOnValueChange(mapped.coerceIn(range.start, range.endInclusive))
        }

        val ink = pixelInkBorder(scheme, dark)
        val shadow = pixelHardShadow(scheme, dark)
        val shade = pixelShade(dark, metrics.bevelStrength)
        val trackBg = scheme.surfaceContainerHigh
        val unfilledSeg = scheme.surfaceVariant
        val filledSeg = scheme.primary
        val segHighlight = pixelHighlight(dark, intense = true)
        val thumbFill = scheme.surfaceContainerLowest

        Box(
            modifier = modifier
                .fillMaxWidth()
                .height(36.dp)
                .alpha(if (enabled) 1f else 0.45f)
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
                val trackH = 14.dp.toPx().roundToInt().toFloat()
                val trackY = ((size.height - trackH) * 0.5f).roundToInt().toFloat()
                val padX = (thumbPx * 0.5f).roundToInt().toFloat()
                val trackW = (size.width - padX * 2f).coerceAtLeast(12f)
                val borderPx = metrics.borderDp.toPx().roundToInt().toFloat().coerceAtLeast(1f)

                // Outer segmented pixel bar housing.
                translate(left = padX, top = trackY) {
                    drawPixelFrame(
                        width = trackW,
                        height = trackH,
                        fill = trackBg,
                        borderColor = ink,
                        shadowColor = shadow,
                        highlightColor = Color.Transparent,
                        stepPx = 2.dp.toPx(),
                        borderPx = borderPx,
                        shadowOffsetPx = 2.dp.toPx(),
                        pressed = false,
                        shadeColor = shade,
                        bevelStrength = 0f,
                    )

                    // 12 discrete blocky pixel segments inside the track.
                    val segments = 12
                    val innerPad = borderPx + 2.dp.toPx().roundToInt().toFloat()
                    val gap = 2.dp.toPx().roundToInt().toFloat()
                    val innerW = (trackW - innerPad * 2f).coerceAtLeast(1f)
                    val innerH = (trackH - innerPad * 2f).coerceAtLeast(2f)
                    val segW = ((innerW - gap * (segments - 1)) / segments).coerceAtLeast(2f)
                    val activeCount = (fraction * segments).roundToInt().coerceIn(0, segments)
                    val hiH = maxOf(1f, (innerH * 0.3f).roundToInt().toFloat())

                    for (i in 0 until segments) {
                        val sx = (innerPad + i * (segW + gap)).roundToInt().toFloat()
                        val active = i < activeCount
                        drawRect(
                            color = if (active) filledSeg else unfilledSeg,
                            topLeft = Offset(sx, innerPad),
                            size = Size(segW, innerH),
                        )
                        if (active && metrics.bevelStrength > 0.05f) {
                            drawRect(
                                color = segHighlight.copy(alpha = segHighlight.alpha * metrics.bevelStrength),
                                topLeft = Offset(sx, innerPad),
                                size = Size(segW, hiH),
                            )
                        }
                    }
                }

                // Square pixel thumb handle.
                val usable = (size.width - thumbPx).coerceAtLeast(0f)
                val thumbX = (usable * fraction).roundToInt().toFloat()
                val thumbY = ((size.height - thumbPx) * 0.5f).roundToInt().toFloat()
                translate(left = thumbX, top = thumbY) {
                    drawPixelFrame(
                        width = thumbPx,
                        height = thumbPx,
                        fill = thumbFill,
                        borderColor = ink,
                        shadowColor = shadow,
                        highlightColor = pixelHighlight(dark, intense = false),
                        stepPx = metrics.stepDp.toPx(),
                        borderPx = borderPx,
                        shadowOffsetPx = metrics.shadowDp.toPx(),
                        pressed = false,
                        shadeColor = shade,
                        bevelStrength = metrics.bevelStrength,
                    )
                    // Center grip pixel dot.
                    val dot = 4.dp.toPx().roundToInt().toFloat()
                    val dotPos = ((thumbPx - dot) * 0.5f).roundToInt().toFloat()
                    drawRect(
                        color = scheme.primary,
                        topLeft = Offset(dotPos, dotPos),
                        size = Size(dot, dot),
                    )
                }
            }
        }
    }

@Composable
private fun RetroSlideToConfirmImpl(
    label: String,
    confirmedLabel: String,
    confirmed: Boolean,
    onConfirm: () -> Unit,
    modifier: Modifier,
    enabled: Boolean,
) {
        val scheme = MaterialTheme.colorScheme
        val tones = AppTheme.tones
        val dark = scheme.surface.luminance() < 0.5f
        val design = LocalDesign.current
        val reduced = isReducedMotion()
        val metrics = design.pixelMetrics(baseStep = 4f, baseBorder = 1.85f, baseShadow = 3.5f)
        val haptics = rememberHaptics()
        val density = LocalDensity.current
        val scope = rememberCoroutineScope()
        val latestOnConfirm by rememberUpdatedState(onConfirm)

        val progress = remember { Animatable(if (confirmed) 1f else 0f) }
        val flash = remember { Animatable(0f) }
        var trackWidthPx by remember { mutableFloatStateOf(1f) }
        val thumbSizeDp = 44.dp
        val padDp = 5.dp
        val thumbPx = with(density) { thumbSizeDp.toPx() }
        val padPx = with(density) { padDp.toPx() }

        LaunchedEffect(confirmed) {
            progress.animateTo(if (confirmed) 1f else 0f, design.motion.fastSpatialSpec())
            if (confirmed && !reduced) {
                flash.snapTo(1f)
                flash.animateTo(0f, tween(durationMillis = 220, easing = LinearEasing))
            }
        }

        val trackFill by animateColorAsState(
            targetValue = if (confirmed) tones.success.subtle else scheme.surfaceContainerHigh,
            label = "pixel.slide.track",
        )
        val thumbFill by animateColorAsState(
            targetValue = if (confirmed) tones.success.base else scheme.primary,
            label = "pixel.slide.thumb",
        )
        val ink = pixelInkBorder(scheme, dark)
        val shadow = pixelHardShadow(scheme, dark)
        val shade = pixelShade(dark, metrics.bevelStrength)

        Box(
            modifier = modifier
                .fillMaxWidth()
                .height(54.dp)
                .alpha(if (enabled) 1f else 0.5f)
                .pixelFrame(
                    fill = trackFill,
                    borderColor = ink,
                    shadowColor = shadow,
                    highlightColor = pixelHighlight(dark),
                    stepDp = metrics.stepDp,
                    borderDp = metrics.borderDp,
                    shadowOffsetDp = metrics.shadowDp,
                    pressed = false,
                    shadeColor = shade,
                    bevelStrength = metrics.bevelStrength * 0.5f,
                )
                .drawBehind {
                    // Stepped pixel fill trail behind the slider thumb.
                    val p = progress.value.coerceIn(0f, 1f)
                    if (p > 0.02f) {
                        val b = metrics.borderDp.toPx()
                        val innerW = (size.width - b * 2f).coerceAtLeast(1f)
                        val blockW = 8.dp.toPx().roundToInt().toFloat().coerceAtLeast(4f)
                        val fillW = (p * innerW).coerceAtMost(innerW)
                        val snappedW = (floor(fillW / blockW) * blockW).coerceAtLeast(0f)
                        if (snappedW > 0f) {
                            drawRect(
                                color = (if (confirmed) tones.success.base else scheme.primary).copy(alpha = 0.18f),
                                topLeft = Offset(b, b),
                                size = Size(snappedW, (size.height - b * 2f).coerceAtLeast(0f)),
                            )
                        }
                    }

                    // Crisp 2-step pixel lock-in flash on confirm.
                    val f = flash.value
                    if (f > 0.02f) {
                        val steppedAlpha = if (f > 0.5f) 0.42f else 0.18f
                        drawPath(
                            path = pixelBevelPath(size.width, size.height, metrics.stepDp.toPx()),
                            color = Color.White.copy(alpha = steppedAlpha),
                        )
                    }
                }
                .onSizeChanged { trackWidthPx = (it.width - thumbPx - padPx * 2f).coerceAtLeast(1f) },
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = if (confirmed) confirmedLabel else label,
                style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.Bold),
                color = if (confirmed) tones.success.onSubtle else scheme.onSurfaceVariant,
                maxLines = 1,
            )

            Box(
                modifier = Modifier
                    .align(Alignment.CenterStart)
                    .padding(padDp)
                    .offset { IntOffset((progress.value * trackWidthPx).roundToInt(), 0) }
                    .size(thumbSizeDp)
                    .pixelFrame(
                        fill = thumbFill,
                        borderColor = ink,
                        shadowColor = shadow.copy(alpha = 0.65f),
                        highlightColor = pixelHighlight(dark, intense = true),
                        stepDp = (metrics.stepDp * 0.7f),
                        borderDp = metrics.borderDp,
                        shadowOffsetDp = 2.dp,
                        pressed = confirmed,
                        shadeColor = shade,
                        bevelStrength = metrics.bevelStrength,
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
                                            flash.animateTo(0f, tween(durationMillis = 220, easing = LinearEasing))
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
                    imageVector = if (confirmed) Lucide.Check else Lucide.ArrowRight,
                    contentDescription = null,
                    modifier = Modifier.size(20.dp),
                    tint = if (confirmed) (if (dark) scheme.surface else Color.White) else scheme.onPrimary,
                )
            }
        }
    }

@Composable
private fun PixelBusySquares(color: Color, modifier: Modifier = Modifier) {
    val reduced = isReducedMotion()
    val step = if (reduced) {
        1
    } else {
        val transition = rememberInfiniteTransition(label = "pixel.busy")
        val raw by transition.animateFloat(
            initialValue = 0f,
            targetValue = 4f,
            animationSpec = infiniteRepeatable(tween(640, easing = LinearEasing), RepeatMode.Restart),
            label = "pixel.busy.step",
        )
        floor(raw).toInt() % 4
    }
    Canvas(modifier) {
        val count = 4
        val gap = 2.dp.toPx().roundToInt().toFloat()
        val sq = ((size.width - gap * (count - 1)) / count).coerceAtMost(size.height).coerceAtLeast(2f)
        val y = ((size.height - sq) * 0.5f).roundToInt().toFloat()
        for (i in 0 until count) {
            val active = i == step
            val trail = (i + 1) % count == step
            val alpha = when {
                active -> 1f
                trail -> 0.55f
                else -> 0.22f
            }
            val lift = if (active) -1.5.dp.toPx() else 0f
            drawRect(
                color = color.copy(alpha = alpha),
                topLeft = Offset((i * (sq + gap)).roundToInt().toFloat(), (y + lift).roundToInt().toFloat()),
                size = Size(sq, sq),
            )
        }
    }
}

@Composable
private fun PixelCheckMark(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val u = (minOf(size.width, size.height) / 6f).coerceAtLeast(1.5f).roundToInt().toFloat()
        val ox = ((size.width - u * 5f) * 0.5f).roundToInt().toFloat()
        val oy = ((size.height - u * 4f) * 0.5f).roundToInt().toFloat()
        drawRect(color, Offset(ox, oy + u * 2f), Size(u, u))
        drawRect(color, Offset(ox + u, oy + u * 3f), Size(u, u))
        drawRect(color, Offset(ox + u * 2f, oy + u * 2f), Size(u, u))
        drawRect(color, Offset(ox + u * 3f, oy + u), Size(u, u))
        drawRect(color, Offset(ox + u * 4f, oy), Size(u, u))
    }
}

object PixelDockNavBarRenderer : NavBarRenderer {
    override val id = PIXEL_DOCK_ID
    override val label = "Pixel Dock"
    override val params = RetroPixelParams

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
        val design = LocalDesign.current
        val metrics = design.pixelMetrics(baseStep = 5f, baseBorder = 2.0f, baseShadow = 4.5f)
        val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)

        val dockFill = scheme.surfaceContainerLow
        val dockBorder = pixelInkBorder(scheme, dark)
        val dockShadow = pixelHardShadow(scheme, dark)
        val dockHighlight = pixelHighlight(dark)
        val dockShade = pixelShade(dark, metrics.bevelStrength)

        val indicatorFill = scheme.primary
        val indicatorBorder = dockBorder
        val indicatorHighlight = pixelHighlight(dark, intense = true)
        val activeTint = scheme.onPrimary
        val inactiveTint = scheme.onSurfaceVariant

        val latestPosition by rememberUpdatedState(position)
        val latestLift by rememberUpdatedState(lift)
        val latestVelocity by rememberUpdatedState(dragVelocity)

        Box(
            modifier = modifier
                .padding(horizontal = 12.dp)
                .widthIn(max = maxWidth)
                .fillMaxWidth()
                .height(FloatingNavBarHeight)
                .pixelFrame(
                    fill = dockFill,
                    borderColor = dockBorder,
                    shadowColor = dockShadow,
                    highlightColor = dockHighlight,
                    stepDp = metrics.stepDp,
                    borderDp = metrics.borderDp,
                    shadowOffsetDp = metrics.shadowDp,
                    pressed = false,
                    shadeColor = dockShade,
                    bevelStrength = metrics.bevelStrength,
                )
                .then(trackModifier),
        ) {
            // Chunky stepped pixel active indicator block.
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
                        val speedStretch = (abs(latestVelocity()) * 2.2f).coerceIn(0f, 1f)
                        val stretch = maxOf(frac * 0.08f, speedStretch * 0.10f) + liftNow * 0.04f

                        val blockW = (slotW * (1f + stretch)).coerceAtMost(trackW).roundToInt().toFloat()
                        val blockH = trackH.roundToInt().toFloat()
                        val centerX = pad + (pos + 0.5f) * slotW
                        val maxLeft = (size.width - pad - blockW).coerceAtLeast(pad)
                        val left = (centerX - blockW * 0.5f).coerceIn(pad, maxLeft).roundToInt().toFloat()
                        val liftOffset = (liftNow * 2.dp.toPx()).roundToInt().toFloat()
                        val top = (pad - liftOffset).roundToInt().toFloat()

                        translate(left = left, top = top) {
                            drawPixelFrame(
                                width = blockW,
                                height = blockH,
                                fill = indicatorFill,
                                borderColor = indicatorBorder,
                                shadowColor = dockShadow.copy(alpha = 0.55f),
                                highlightColor = indicatorHighlight,
                                stepPx = (metrics.stepDp.toPx() * 0.7f),
                                borderPx = maxOf(1.5f, metrics.borderDp.toPx() * 0.85f),
                                shadowOffsetPx = (1.5f + liftNow * 2f).dp.toPx(),
                                pressed = false,
                                shadeColor = dockShade,
                                bevelStrength = metrics.bevelStrength,
                            )
                        }
                    },
            )

            val baseTypography = MaterialTheme.typography
            val dockTypography = remember(baseTypography) {
                baseTypography.copy(labelSmall = baseTypography.labelSmall.copy(fontFamily = FontFamily.Monospace))
            }
            MaterialTheme(typography = dockTypography) {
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

object PixelGridAtmosphere : AtmosphereRenderer {
    override val id = PIXEL_GRID_ID
    override val label = "Pixel Grid"

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) {
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.surface.luminance() < 0.5f
        val clamped = intensity.coerceIn(0f, 1f)
        if (clamped <= 0.01f) return

        val dotColor = lerp(scheme.onBackground, scheme.primary, 0.3f)
            .copy(alpha = (if (dark) 0.08f else 0.06f) * clamped)
        val accentColor = scheme.primary.copy(alpha = (if (dark) 0.11f else 0.08f) * clamped)
        val scanlineColor = (if (dark) Color.Black else scheme.onBackground)
            .copy(alpha = (if (dark) 0.08f else 0.022f) * clamped)

        Spacer(
            modifier.drawWithCache {
                val grain = pixelGrain(size, 1.dp.toPx(), 3.dp.toPx(), 12.dp.toPx())
                onDrawBehind {
                    drawPath(grain.scanlines, scanlineColor)
                    drawPath(grain.dots, dotColor)
                    drawPath(grain.accents, accentColor)
                }
            },
        )
    }
}

private class PixelGrain(val scanlines: Path, val dots: Path, val accents: Path)

/**
 * Cartridge-paper grain: 1px CRT scanlines, a half-cell staggered halftone of micro-dots and a
 * sparse lattice of double-size accent dots. Every rect snaps to whole pixels so nothing blurs.
 */
private fun pixelGrain(size: Size, dotPx: Float, scanPx: Float, cellPx: Float): PixelGrain {
    val px = dotPx.roundToInt().coerceAtLeast(1).toFloat()
    val scanStep = scanPx.roundToInt().coerceAtLeast(3).toFloat()
    val cell = cellPx.roundToInt().coerceAtLeast(8)
    val scanlines = Path()
    var y = 0f
    while (y < size.height) {
        scanlines.addRect(Rect(0f, y, size.width, y + px))
        y += scanStep
    }
    val dots = Path()
    val accents = Path()
    var row = 0
    var gy = cell / 2
    while (gy < size.height) {
        var col = 0
        var gx = if (row % 2 == 0) cell / 2 else cell
        while (gx < size.width) {
            val accent = row % 4 == 1 && col % 4 == 2
            val d = if (accent) px * 2f else px
            (if (accent) accents else dots).addRect(Rect(gx.toFloat(), gy.toFloat(), gx + d, gy + d))
            gx += cell
            col++
        }
        gy += cell
        row++
    }
    return PixelGrain(scanlines, dots, accents)
}
