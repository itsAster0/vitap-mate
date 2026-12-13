package vitapmate.themes.liquidglass

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.drag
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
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
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp as lerpDp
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
import vitapmate.ui.system.AURORA_ATMOSPHERE_ID
import vitapmate.ui.system.ActionPhase
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.ButtonKind
import vitapmate.ui.system.ControlRenderer
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.DesignPreset
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.MOTION_FLUID
import vitapmate.ui.system.NavBarRenderer
import vitapmate.ui.system.PreviewKind
import vitapmate.ui.system.SharedNavItem
import vitapmate.ui.system.SurfaceRenderer
import vitapmate.ui.system.SurfaceRole
import vitapmate.ui.system.ThemePack
import vitapmate.ui.system.ThemePalette
import vitapmate.ui.system.isReducedMotion
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

private const val LIQUID_CRYSTAL_PALETTE_ID = "liquid_crystal"

/**
 * Liquid Glass theme pack inspired by optical refraction physics:
 * refracting lenses, spring press-swell, droplet merge actions, clear flip/slide lenses,
 * and glossy Fresnel rims.
 */
object LiquidGlassPack : ThemePack {
    override val id = LIQUID_GLASS_ID

    override val preset = DesignPreset(
        id = LIQUID_GLASS_ID,
        label = "Liquid Glass",
        tagline = "Refracting lenses, spring swell & glossy rims",
        badge = "Lab",
        config = DesignConfig(
            presetId = LIQUID_GLASS_ID,
            surfaceId = LIQUID_GLASS_ID,
            controlsId = LIQUID_GLASS_ID,
            navBarId = LIQUID_GLASS_ID,
            atmosphereId = AURORA_ATMOSPHERE_ID,
            paletteId = LIQUID_CRYSTAL_PALETTE_ID,
            motionId = MOTION_FLUID,
            cornerScale = 1.1f,
            atmosphereIntensity = 0.45f,
            params = mapOf(
                PARAM_GLASS_BLUR to 0.55f,
                PARAM_GLASS_REFRACTION to 0.65f,
                PARAM_GLASS_DISPERSION to 0.45f,
                PARAM_GLASS_TINT to 0.28f,
                PARAM_GLASS_RIM to 0.75f,
            ),
        ),
        previewPrimary = Color(0xFF0070DC),
        previewSurface = Color(0xFFEAF1F9),
        previewAccent = Color(0xFF67D4FF),
        previewKind = PreviewKind.Glass,
    )

    override val surfaces: List<SurfaceRenderer> = listOf(LiquidGlassSurfaceRenderer)
    override val controls: List<ControlRenderer> = listOf(LiquidGlassControlRenderer)
    override val navBars: List<NavBarRenderer> = listOf(LiquidGlassNavBarRenderer)
    override val palettes: List<ThemePalette> = listOf(CrystalGlassPalette)
}

private val CrystalGlassPalette = ThemePalette(
    id = LIQUID_CRYSTAL_PALETTE_ID,
    label = "Crystal Glass",
    primarySwatch = Color(0xFF0070DC),
    accentSwatch = Color(0xFF67D4FF),
    surfaceSwatch = Color(0xFFEAF1F9),
    resolve = ::resolveCrystalGlassPalette,
)

private fun resolveCrystalGlassPalette(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val scheme = if (!dark) {
        lightColorScheme(
            primary = Color(0xFF0070DC),
            onPrimary = Color(0xFFFFFFFF),
            primaryContainer = Color(0xFFD4EBFF),
            onPrimaryContainer = Color(0xFF002B54),
            inversePrimary = Color(0xFF7AD6FF),
            secondary = Color(0xFF3B5C7A),
            onSecondary = Color(0xFFFFFFFF),
            secondaryContainer = Color(0xFFDAE9F7),
            onSecondaryContainer = Color(0xFF0E2F4C),
            tertiary = Color(0xFF5B5CE6),
            onTertiary = Color(0xFFFFFFFF),
            tertiaryContainer = Color(0xFFE3E4FF),
            onTertiaryContainer = Color(0xFF1A1B66),
            background = Color(0xFFEAF1F9),
            onBackground = Color(0xFF0D1726),
            surface = Color(0xFFEAF1F9),
            onSurface = Color(0xFF0D1726),
            surfaceVariant = Color(0xFFDCE6F2),
            onSurfaceVariant = Color(0xFF47586E),
            surfaceTint = Color(0xFF0070DC),
            inverseSurface = Color(0xFF172233),
            inverseOnSurface = Color(0xFFEEF4FA),
            error = Color(0xFFC82838),
            onError = Color(0xFFFFFFFF),
            errorContainer = Color(0xFFFFDAD8),
            onErrorContainer = Color(0xFF490610),
            outline = Color(0xFF7B8FA8),
            outlineVariant = Color(0xFFC2D1E3),
            scrim = Color(0xFF0A1424),
            surfaceBright = Color(0xFFFFFFFF),
            surfaceDim = Color(0xFFD7E2EE),
            surfaceContainerLowest = Color(0xFFFFFFFF),
            surfaceContainerLow = Color(0xFFF4F8FD),
            surfaceContainer = Color(0xFFECF3FA),
            surfaceContainerHigh = Color(0xFFE1EBF6),
            surfaceContainerHighest = Color(0xFFD6E3F1),
        )
    } else {
        val bg = if (pureBlack) Color.Black else Color(0xFF070D17)
        val lowest = if (pureBlack) Color.Black else Color(0xFF050911)
        val low = if (pureBlack) Color(0xFF0F1624) else Color(0xFF111A2B)
        val mid = if (pureBlack) Color(0xFF141E30) else Color(0xFF162238)
        val high = if (pureBlack) Color(0xFF1B273E) else Color(0xFF1E2D47)
        val highest = if (pureBlack) Color(0xFF23324E) else Color(0xFF273959)
        darkColorScheme(
            primary = Color(0xFF67D4FF),
            onPrimary = Color(0xFF031B29),
            primaryContainer = Color(0xFF0E3954),
            onPrimaryContainer = Color(0xFFD4F3FF),
            inversePrimary = Color(0xFF0070DC),
            secondary = Color(0xFFA2C4E4),
            onSecondary = Color(0xFF0C2236),
            secondaryContainer = Color(0xFF182A42),
            onSecondaryContainer = Color(0xFFD8EEFF),
            tertiary = Color(0xFFA78BFA),
            onTertiary = Color(0xFF21104F),
            tertiaryContainer = Color(0xFF33236B),
            onTertiaryContainer = Color(0xFFEBE4FF),
            background = bg,
            onBackground = Color(0xFFF0F6FC),
            surface = bg,
            onSurface = Color(0xFFF0F6FC),
            surfaceVariant = Color(0xFF1C2940),
            onSurfaceVariant = Color(0xFF9EB3CC),
            surfaceTint = Color(0xFF67D4FF),
            inverseSurface = Color(0xFFEEF4FA),
            inverseOnSurface = Color(0xFF101929),
            error = Color(0xFFFF6B7A),
            onError = Color(0xFF38000A),
            errorContainer = Color(0xFF66111D),
            onErrorContainer = Color(0xFFFFDADB),
            outline = Color(0xFF5D7494),
            outlineVariant = Color(0xFF263652),
            scrim = Color.Black,
            surfaceBright = Color(0xFF2B3E5E),
            surfaceDim = lowest,
            surfaceContainerLowest = lowest,
            surfaceContainerLow = low,
            surfaceContainer = mid,
            surfaceContainerHigh = high,
            surfaceContainerHighest = highest,
        )
    }
    val accent = Tone(
        base = scheme.primary,
        subtle = if (dark) Color(0xFF0F2D42) else Color(0xFFDDF0FF),
        onSubtle = scheme.onPrimaryContainer,
    )
    return scheme to AppPalette.fromSeed(scheme, dark, accent, scheme.primary)
}

object LiquidGlassSurfaceRenderer : SurfaceRenderer {
    override val id = LIQUID_GLASS_ID
    override val label = "Liquid Glass"
    override val needsBackdrop = true
    override val params = LiquidGlassThemeParams

    @Composable
    override fun containerShape(role: SurfaceRole, fallback: Shape): Shape {
        val shapes = LocalDesign.current.shapes
        return when (role) {
            SurfaceRole.Chip -> CircleShape
            SurfaceRole.Card, SurfaceRole.Dialog -> RoundedCornerShape(shapes.cornerRadius(26.dp))
            SurfaceRole.Tile, SurfaceRole.TilePrimary, SurfaceRole.Panel ->
                RoundedCornerShape(shapes.cornerRadius(22.dp))
            SurfaceRole.Toast -> RoundedCornerShape(shapes.cornerRadius(28.dp))
            SurfaceRole.Sheet -> RoundedCornerShape(
                topStart = shapes.cornerRadius(28.dp),
                topEnd = shapes.cornerRadius(28.dp),
            )
            SurfaceRole.TopBar, SurfaceRole.Input -> fallback
        }
    }

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape = when (role) {
        BadgeRole.Avatar, BadgeRole.Watermark -> CircleShape
        BadgeRole.Hero, BadgeRole.Status -> if (variant == 1) RoundedCornerShape(34) else CircleShape
        BadgeRole.Icon -> RoundedCornerShape(36)
    }

    @Composable
    override fun Badge(
        role: BadgeRole,
        fill: Color,
        modifier: Modifier,
        variant: Int,
        borderColor: Color?,
        content: @Composable BoxScope.() -> Unit,
    ) = GlassBadgeImpl(
        shape = badgeShape(role, variant),
        role = role,
        fill = fill,
        modifier = modifier,
        borderColor = borderColor,
        content = content,
    )

    @Composable
    override fun TopBarDecoration(modifier: Modifier) = GlassTopBarHairline(modifier)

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
        val glass = rememberLiquidGlassParams()
        val dark = scheme.surface.luminance() < 0.5f

        // Plain, legible content panels with only a subtle translucent specular edge.
        if (role == SurfaceRole.Panel) {
            val panelFill = lerp(fill, scheme.surface, if (dark) 0.12f else 0.16f)
            val edgeColor = borderColor ?: if (dark) {
                Color.White.copy(alpha = (0.10f * glass.rim).coerceIn(0.04f, 0.16f))
            } else {
                scheme.outlineVariant.copy(alpha = (0.45f * (0.4f + 0.6f * glass.rim)).coerceIn(0.18f, 0.55f))
            }
            val borderW = (1f * design.config.borderScale).coerceIn(0.5f, 2f).dp
            Box(
                modifier = modifier
                    .clip(shape)
                    .background(panelFill, shape)
                    .border(borderW, edgeColor, shape)
                    .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
                    .padding(padding),
                content = content,
            )
            return
        }

        val tintColor = when (role) {
            SurfaceRole.TilePrimary -> fill
            SurfaceRole.Dialog, SurfaceRole.Sheet, SurfaceRole.Toast ->
                lerp(fill, if (dark) scheme.surfaceContainerHigh else Color.White, if (dark) 0.2f else 0.45f)
            SurfaceRole.TopBar ->
                lerp(scheme.surface, if (dark) scheme.surfaceContainerHigh else Color.White, 0.35f)
            SurfaceRole.Input ->
                lerp(fill, scheme.surfaceContainerLow, 0.4f)
            else ->
                lerp(fill, if (dark) scheme.surfaceContainerHigh else Color.White, if (dark) 0.15f else 0.35f)
        }

        val tintAlpha = when (role) {
            SurfaceRole.Dialog, SurfaceRole.Sheet -> (glass.tint + 0.42f).coerceIn(0.52f, 0.86f)
            SurfaceRole.Toast -> (glass.tint + 0.34f).coerceIn(0.46f, 0.82f)
            SurfaceRole.TilePrimary -> (glass.tint + 0.48f).coerceIn(0.62f, 0.88f)
            SurfaceRole.TopBar -> (glass.tint + 0.24f).coerceIn(0.32f, 0.72f)
            SurfaceRole.Input -> (glass.tint + 0.30f).coerceIn(0.40f, 0.76f)
            SurfaceRole.Chip -> (glass.tint + 0.12f).coerceIn(0.18f, 0.62f)
            SurfaceRole.Card, SurfaceRole.Tile, SurfaceRole.Panel -> (glass.tint + 0.22f).coerceIn(0.30f, 0.74f)
        }

        val elevationDp = when (role) {
            SurfaceRole.Dialog, SurfaceRole.Sheet -> 12f
            SurfaceRole.Toast -> 10f
            SurfaceRole.Card, SurfaceRole.TilePrimary -> 4f
            SurfaceRole.Tile, SurfaceRole.Chip -> 2f
            else -> 0f
        } * design.config.shadowScale

        val lensBoost = when (role) {
            SurfaceRole.Toast, SurfaceRole.Chip -> 0.06f
            SurfaceRole.Dialog, SurfaceRole.Sheet -> 0.03f
            else -> 0.04f
        }
        val refractionScale = when (role) {
            SurfaceRole.Input -> 0.55f
            SurfaceRole.Dialog, SurfaceRole.Sheet -> 0.80f
            else -> 1.0f
        }
        val rimScale = when (role) {
            SurfaceRole.Input -> 0.70f
            SurfaceRole.Toast, SurfaceRole.Chip -> 1.15f
            else -> 1.0f
        }

        val shellModifier = modifier
            .then(
                if (elevationDp > 0.2f) {
                    Modifier.graphicsLayer {
                        shadowElevation = elevationDp.dp.toPx()
                        this.shape = shape
                        clip = false
                    }
                } else {
                    Modifier
                },
            )
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)

        GlassLensBackdrop(
            shape = shape,
            tintColor = tintColor,
            tintAlpha = tintAlpha,
            params = glass,
            modifier = shellModifier,
            lensBoost = lensBoost,
            refractionScale = refractionScale,
            rimScale = rimScale,
            borderColor = borderColor,
            contentPadding = padding,
            dark = dark,
            content = content,
        )
    }
}

object LiquidGlassControlRenderer : ControlRenderer {
    override val id = LIQUID_GLASS_ID
    override val label = "Liquid Glass"
    override val needsBackdrop = true
    override val params = LiquidGlassThemeParams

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
        val design = LocalDesign.current
        val glass = rememberLiquidGlassParams()
        val reduced = isReducedMotion()
        val dark = scheme.surface.luminance() < 0.5f
        val enabled = onPress != null

        val interactionSource = remember { MutableInteractionSource() }
        val pressed by interactionSource.collectIsPressedAsState()
        val swell by animateFloatAsState(
            targetValue = if (pressed && enabled) 1.045f else 1f,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.62f, stiffness = 620f),
            label = "glass.btn.swell",
        )

        val pillShape = design.shapes.pill
        val style = when (kind) {
            ButtonKind.Primary -> GlassControlStyle(
                tintColor = scheme.primary,
                tintAlpha = (0.74f + glass.tint * 0.16f).coerceIn(0.74f, 0.90f),
                contentColor = scheme.onPrimary,
                rimScale = 1.15f,
            )
            ButtonKind.Danger -> GlassControlStyle(
                tintColor = scheme.error,
                tintAlpha = (0.76f + glass.tint * 0.14f).coerceIn(0.76f, 0.90f),
                contentColor = scheme.onError,
                rimScale = 1.15f,
            )
            ButtonKind.Tonal -> GlassControlStyle(
                tintColor = lerp(scheme.secondaryContainer, if (dark) scheme.primary else Color.White, 0.18f),
                tintAlpha = (0.28f + glass.tint * 0.32f).coerceIn(0.28f, 0.68f),
                contentColor = scheme.onSecondaryContainer,
                rimScale = 1.05f,
            )
            ButtonKind.Outline -> GlassControlStyle(
                tintColor = if (dark) scheme.surfaceContainerHigh else Color.White,
                tintAlpha = (0.14f + glass.tint * 0.24f).coerceIn(0.14f, 0.48f),
                contentColor = scheme.onSurface,
                rimScale = 1.25f,
            )
            ButtonKind.Ghost -> GlassControlStyle(
                tintColor = if (dark) Color.White else scheme.primary,
                tintAlpha = if (pressed) 0.14f else 0.0f,
                contentColor = scheme.primary,
                rimScale = if (pressed) 0.75f else 0.0f,
            )
        }
        val tintColor = style.tintColor
        val tintAlpha = style.tintAlpha
        val contentColor = style.contentColor
        val rimScale = style.rimScale

        val btnModifier = modifier
            .defaultMinSize(minHeight = size.min)
            .graphicsLayer {
                scaleX = swell
                scaleY = swell
                alpha = if (enabled) 1f else 0.45f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = { onPress?.invoke() },
            )

        if (kind == ButtonKind.Ghost && !pressed) {
            Box(
                modifier = btnModifier.clip(pillShape).padding(size.padding),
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
            return
        }

        GlassLensBackdrop(
            shape = pillShape,
            tintColor = tintColor,
            tintAlpha = tintAlpha,
            params = glass,
            modifier = btnModifier,
            lensBoost = if (pressed) 0.10f else 0.05f,
            refractionScale = if (pressed) 1.2f else 1.0f,
            rimScale = rimScale,
            borderColor = if (kind == ButtonKind.Outline) scheme.outline.copy(alpha = 0.35f) else null,
            contentAlignment = Alignment.Center,
            contentPadding = size.padding,
            dark = dark,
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
        val design = LocalDesign.current
        val glass = rememberLiquidGlassParams()
        val reduced = isReducedMotion()
        val dark = scheme.surface.luminance() < 0.5f

        val merged = phase != ActionPhase.Idle
        val interactive = phase == ActionPhase.Idle && onPress != null
        val interactionSource = remember { MutableInteractionSource() }
        val pressed by interactionSource.collectIsPressedAsState()

        val swell by animateFloatAsState(
            targetValue = if (pressed && interactive) 1.04f else 1f,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.62f, stiffness = 620f),
            label = "glass.action.swell",
        )
        // One shared, lightly damped spring so gap, droplet and bridge move as a single liquid body.
        val mergeProgress by animateFloatAsState(
            targetValue = if (merged) 1f else 0f,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.8f, stiffness = 360f),
            label = "glass.action.merge",
        )
        val dropletGap by animateDpAsState(
            targetValue = if (merged) 0.dp else 8.dp,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.8f, stiffness = 360f),
            label = "glass.action.gap",
        )
        val dropletDiameter by animateDpAsState(
            targetValue = if (merged) 0.dp else size.min,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.8f, stiffness = 360f),
            label = "glass.action.drop",
        )
        // Absorb wobble: the pill bulges toward the droplet mid-merge, then settles.
        val absorb = if (reduced) 0f else sin(PI.toFloat() * mergeProgress.coerceIn(0f, 1f))
        val baseTint by animateColorAsState(
            targetValue = if (phase == ActionPhase.Done) tones.success.base else scheme.primary,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.85f, stiffness = 460f),
            label = "glass.action.tint",
        )
        val contentColor = if (phase == ActionPhase.Done) scheme.surface else scheme.onPrimary
        val pillShape = design.shapes.pill
        val tintAlpha = (0.76f + glass.tint * 0.14f).coerceIn(0.76f, 0.90f)

        val label = when (phase) {
            ActionPhase.Idle -> idleLabel
            ActionPhase.Busy -> busyLabel
            ActionPhase.Done -> doneLabel
        }

        // Merge verb: idle shows main glass pill + floating circular arrow droplet 8.dp to the right
        // joined by a concave liquid bridge; Busy/Done melts the droplet smoothly into the pill.
        Layout(
            modifier = modifier
                .graphicsLayer {
                    scaleX = swell
                    scaleY = swell
                    alpha = if (interactive || merged) 1f else 0.45f
                }
                .clickable(
                    interactionSource = interactionSource,
                    indication = null,
                    enabled = interactive,
                    role = Role.Button,
                    onClick = { onPress?.invoke() },
                ),
            content = {
                // 0: Main glass pill
                GlassLensBackdrop(
                    shape = pillShape,
                    tintColor = baseTint,
                    tintAlpha = tintAlpha,
                    params = glass,
                    modifier = Modifier
                        .defaultMinSize(minHeight = size.min)
                        .graphicsLayer {
                            transformOrigin = TransformOrigin(1f, 0.5f)
                            scaleX = 1f + 0.035f * absorb
                            scaleY = 1f - 0.02f * absorb
                        },
                    lensBoost = if (pressed) 0.09f else 0.05f + 0.04f * absorb,
                    rimScale = 1.15f,
                    contentAlignment = Alignment.Center,
                    contentPadding = size.padding,
                    dark = dark,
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
                                    ActionPhase.Done -> Icon(
                                        Lucide.Check,
                                        contentDescription = null,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    ActionPhase.Idle -> icon?.let {
                                        Icon(it, contentDescription = null, modifier = Modifier.size(18.dp))
                                    }
                                }
                                Text(label, maxLines = 1)
                            }
                        }
                    }
                }

                // 1: Surface-tension bridge spanning the gap, tapering into the shrinking droplet
                Canvas(Modifier) {
                    drawLiquidBridge(
                        tint = baseTint,
                        tintAlpha = tintAlpha,
                        dropHalf = dropletDiameter.toPx() * 0.5f,
                        merge = mergeProgress,
                        rim = glass.rim,
                    )
                }

                // 2: Separate floating circular arrow droplet
                val arrowAlpha = (1f - mergeProgress * 1.7f).coerceIn(0f, 1f)
                GlassLensBackdrop(
                    shape = CircleShape,
                    tintColor = baseTint,
                    tintAlpha = tintAlpha,
                    params = glass,
                    lensBoost = 0.09f,
                    refractionScale = 1.15f,
                    rimScale = 1.2f,
                    contentAlignment = Alignment.Center,
                    dark = dark,
                ) {
                    if (arrowAlpha > 0.02f) {
                        Icon(
                            Lucide.ArrowRight,
                            contentDescription = null,
                            modifier = Modifier
                                .size(18.dp)
                                .graphicsLayer {
                                    alpha = arrowAlpha
                                    scaleX = 0.7f + 0.3f * arrowAlpha
                                    scaleY = 0.7f + 0.3f * arrowAlpha
                                },
                            tint = contentColor,
                        )
                    }
                }
            },
        ) { measurables, constraints ->
            val minH = size.min.roundToPx()
            val gapPx = dropletGap.roundToPx().coerceAtLeast(0)
            val dropPx = dropletDiameter.roundToPx().coerceAtLeast(0)
            val reserved = if (dropPx > 0) dropPx + gapPx else 0
            val maxPillW = (constraints.maxWidth - reserved).coerceAtLeast(0)
            val minPillW = if (constraints.hasFixedWidth) maxPillW else 0

            val pillPlaceable = measurables[0].measure(
                constraints.copy(
                    minWidth = minPillW,
                    maxWidth = maxPillW,
                    minHeight = maxOf(constraints.minHeight, minH),
                ),
            )
            val h = pillPlaceable.height.coerceAtLeast(minH)
            val overlap = (h * 0.24f).roundToInt()
            val bridgeW = if (dropPx > 2) (gapPx + overlap * 2).coerceAtLeast(0) else 0
            val bridgePlaceable = measurables[1].measure(Constraints.fixed(width = bridgeW, height = h))
            val dropPlaceable = measurables[2].measure(Constraints.fixed(width = dropPx, height = dropPx))

            val totalW = (pillPlaceable.width + reserved).coerceIn(constraints.minWidth, constraints.maxWidth)
            layout(totalW, h) {
                if (dropPx > 2 && bridgePlaceable.width > 0) {
                    bridgePlaceable.placeRelative((pillPlaceable.width - overlap).coerceAtLeast(0), 0)
                }
                pillPlaceable.placeRelative(0, 0)
                if (dropPx > 0) {
                    val dropX = pillPlaceable.width + gapPx
                    val dropY = (h - dropPlaceable.height) / 2
                    dropPlaceable.placeRelative(dropX, dropY)
                }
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
        val glass = rememberLiquidGlassParams()
        val reduced = isReducedMotion()
        val dark = scheme.surface.luminance() < 0.5f
        val enabled = onPress != null

        val interactionSource = remember { MutableInteractionSource() }
        val pressed by interactionSource.collectIsPressedAsState()
        val swell by animateFloatAsState(
            targetValue = if (pressed && enabled) 1.08f else 1f,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.60f, stiffness = 640f),
            label = "glass.icon.swell",
        )

        val style = when (kind) {
            IconActionKind.Filled -> GlassControlStyle(
                tintColor = scheme.primary,
                tintAlpha = (0.76f + glass.tint * 0.14f).coerceIn(0.76f, 0.90f),
                contentColor = scheme.onPrimary,
                rimScale = 1.2f,
            )
            IconActionKind.Tonal -> GlassControlStyle(
                tintColor = lerp(scheme.secondaryContainer, if (dark) scheme.primary else Color.White, 0.15f),
                tintAlpha = (0.30f + glass.tint * 0.30f).coerceIn(0.30f, 0.66f),
                contentColor = scheme.onSecondaryContainer,
                rimScale = 1.1f,
            )
            IconActionKind.Outline -> GlassControlStyle(
                tintColor = if (dark) scheme.surfaceContainerHigh else Color.White,
                tintAlpha = (0.16f + glass.tint * 0.22f).coerceIn(0.16f, 0.46f),
                contentColor = scheme.onSurface,
                rimScale = 1.3f,
            )
            IconActionKind.Plain -> GlassControlStyle(
                tintColor = if (dark) scheme.surfaceContainerHigh else Color.White,
                tintAlpha = if (pressed) 0.34f else 0.16f,
                contentColor = scheme.onSurface,
                rimScale = if (pressed) 1.1f else 0.70f,
            )
        }
        val tintColor = style.tintColor
        val tintAlpha = style.tintAlpha
        val contentColor = style.contentColor
        val rimScale = style.rimScale

        GlassLensBackdrop(
            shape = CircleShape,
            tintColor = tintColor,
            tintAlpha = tintAlpha,
            params = glass,
            modifier = modifier
                .size(44.dp)
                .semantics { contentDescription = label }
                .graphicsLayer {
                    scaleX = swell
                    scaleY = swell
                    alpha = if (enabled) 1f else 0.42f
                }
                .clickable(
                    interactionSource = interactionSource,
                    indication = null,
                    enabled = enabled,
                    role = Role.Button,
                    onClick = { onPress?.invoke() },
                ),
            lensBoost = if (pressed) 0.12f else 0.06f,
            refractionScale = if (pressed) 1.25f else 1.0f,
            rimScale = rimScale,
            borderColor = if (kind == IconActionKind.Outline) scheme.outline.copy(alpha = 0.35f) else null,
            contentAlignment = Alignment.Center,
            dark = dark,
        ) {
            CompositionLocalProvider(LocalContentColor provides contentColor) {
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
        val design = LocalDesign.current
        val glass = rememberLiquidGlassParams()
        val reduced = isReducedMotion()
        val dark = scheme.surface.luminance() < 0.5f

        val interactionSource = remember { MutableInteractionSource() }
        val pressed by interactionSource.collectIsPressedAsState()
        val swell by animateFloatAsState(
            targetValue = when {
                !enabled -> 1f
                pressed -> 1.045f
                selected -> 1.02f
                else -> 1f
            },
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.64f, stiffness = 620f),
            label = "glass.chip.swell",
        )
        val tintColor by animateColorAsState(
            targetValue = if (selected) {
                scheme.primary
            } else {
                if (dark) scheme.surfaceContainerHigh else Color.White
            },
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.85f, stiffness = 500f),
            label = "glass.chip.tint",
        )
        val tintAlpha by animateFloatAsState(
            targetValue = if (selected) {
                (0.70f + glass.tint * 0.18f).coerceIn(0.70f, 0.88f)
            } else {
                (0.18f + glass.tint * 0.24f).coerceIn(0.18f, 0.48f)
            },
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.85f, stiffness = 500f),
            label = "glass.chip.alpha",
        )
        val contentColor by animateColorAsState(
            targetValue = if (selected) scheme.onPrimary else scheme.onSurface,
            animationSpec = if (reduced) tween(1) else tween(140),
            label = "glass.chip.content",
        )

        GlassLensBackdrop(
            shape = design.shapes.pill,
            tintColor = tintColor,
            tintAlpha = tintAlpha,
            params = glass,
            modifier = modifier
                .defaultMinSize(minHeight = 34.dp)
                .semantics { this.selected = selected }
                .graphicsLayer {
                    scaleX = swell
                    scaleY = swell
                    alpha = if (enabled) 1f else 0.45f
                }
                .clickable(
                    interactionSource = interactionSource,
                    indication = null,
                    enabled = enabled,
                    role = Role.Tab,
                    onClick = onClick,
                ),
            lensBoost = if (selected || pressed) 0.08f else 0.04f,
            rimScale = if (selected) 1.25f else 0.95f,
            contentAlignment = Alignment.Center,
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 7.dp),
            dark = dark,
        ) {
            CompositionLocalProvider(LocalContentColor provides contentColor) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    icon?.let { Icon(it, contentDescription = null, modifier = Modifier.size(16.dp)) }
                    Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 1)
                }
            }
        }
    }

    @Composable
    override fun Switch(
        checked: Boolean,
        onCheckedChange: ((Boolean) -> Unit)?,
        modifier: Modifier,
        enabled: Boolean,
    ) = GlassSwitchImpl(checked, onCheckedChange, modifier, enabled)

    @Composable
    override fun Slider(
        value: Float,
        onValueChange: (Float) -> Unit,
        modifier: Modifier,
        valueRange: ClosedFloatingPointRange<Float>,
        enabled: Boolean,
        onValueChangeFinished: (() -> Unit)?,
    ) = GlassSliderImpl(value, onValueChange, modifier, valueRange, enabled, onValueChangeFinished)

    @Composable
    override fun SlideToConfirm(
        label: String,
        confirmedLabel: String,
        confirmed: Boolean,
        onConfirm: () -> Unit,
        modifier: Modifier,
        enabled: Boolean,
    ) = GlassSlideToConfirmImpl(label, confirmedLabel, confirmed, onConfirm, modifier, enabled)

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
    ) = GlassProgressTrackImpl(progress, color, modifier, height, trackColor, haloColor, threshold, marker)

    @Composable
    override fun SegmentedChrome(
        modifier: Modifier,
        content: @Composable BoxScope.() -> Unit,
    ) = GlassSegmentedChromeImpl(modifier, content)

    @Composable
    override fun SegmentedPill(
        modifier: Modifier,
        fill: Color,
        borderColor: Color?,
    ) = GlassSegmentedPillImpl(modifier, fill, borderColor)

    @Composable
    override fun ThemedIcon(
        icon: ImageVector,
        contentDescription: String?,
        modifier: Modifier,
        tint: Color,
    ) = GlassThemedIcon(icon, contentDescription, modifier, tint)
}

@Composable
private fun GlassBadgeImpl(
    shape: Shape,
    role: BadgeRole,
    fill: Color,
    modifier: Modifier,
    borderColor: Color?,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val glass = rememberLiquidGlassParams()
    val dark = scheme.surface.luminance() < 0.5f
    val borderScale = design.config.borderScale.coerceIn(0.6f, 1.8f)

    // Distinguish bold jewel fills (primary, success.base, accent) from subtle tonal containers
    val isSolidFill = fill.alpha >= 0.95f && abs(fill.luminance() - scheme.surface.luminance()) > 0.24f
    val baseAlpha = if (isSolidFill) 0.78f else 0.55f
    val tintAlpha = if (fill.alpha < 0.95f) (fill.alpha * 0.55f).coerceIn(0f, 0.55f) else baseAlpha
    val tintColor = if (fill.alpha > 0.005f) fill.copy(alpha = 1f) else Color.Transparent
    val elevationDp = if (fill.alpha > 0.05f && role != BadgeRole.Watermark) {
        (if (role == BadgeRole.Hero || role == BadgeRole.Status) 4f else 2f) * design.config.shadowScale
    } else {
        0f
    }
    val rim = (glass.rim * 1.25f).coerceIn(0.25f, 1.4f)

    val badgeModifier = modifier.then(
        if (elevationDp > 0.2f) {
            Modifier.graphicsLayer {
                shadowElevation = elevationDp.dp.toPx()
                this.shape = shape
                clip = false
            }
        } else {
            Modifier
        },
    )

    GlassLensBackdrop(
        shape = shape,
        tintColor = tintColor,
        tintAlpha = tintAlpha,
        params = glass,
        modifier = badgeModifier,
        lensBoost = 0.10f,
        refractionScale = 1.20f,
        blurScale = 0.65f,
        rimScale = 1.35f,
        borderColor = borderColor,
        contentAlignment = Alignment.Center,
        dark = dark,
    ) {
        // Jewel interior: depth shadow, upper-left key + crescent, lower-right caustic focus
        Box(Modifier.matchParentSize().drawBehind { drawJewelInterior(tintColor, isSolidFill, dark, rim) })

        content()

        // Faceted Fresnel rim (even over avatar photos): eased dual-pole outer stroke plus a thin
        // inset caustic on the lower-right where light focuses back through the jewel.
        Box(
            Modifier
                .matchParentSize()
                .drawBehind {
                    if (size.width <= 2f || size.height <= 2f) return@drawBehind
                    val outline = shape.createOutline(size, layoutDirection, this)
                    val tlAlpha = ((if (dark) 0.54f else 0.90f) * rim).coerceIn(0f, 0.96f)
                    val brAlpha = ((if (dark) 0.26f else 0.50f) * rim).coerceIn(0f, 0.72f)
                    val strokePx = (1.35.dp.toPx() * borderScale).coerceAtLeast(1f)
                    drawOutline(
                        outline = outline,
                        brush = Brush.linearGradient(
                            colorStops = arrayOf(
                                0.0f to Color.White.copy(alpha = tlAlpha),
                                0.18f to Color.White.copy(alpha = tlAlpha * 0.55f),
                                0.4f to Color.White.copy(alpha = (tlAlpha * 0.14f).coerceIn(0f, 0.26f)),
                                0.7f to Color.White.copy(alpha = brAlpha * 0.12f),
                                0.88f to Color.White.copy(alpha = brAlpha * 0.6f),
                                1.0f to Color.White.copy(alpha = brAlpha),
                            ),
                            start = Offset.Zero,
                            end = Offset(size.width, size.height),
                        ),
                        style = Stroke(width = strokePx),
                    )
                    val inset = strokePx + 1.6.dp.toPx()
                    val inner = Size(size.width - inset * 2f, size.height - inset * 2f)
                    if (inner.minDimension > 4f) {
                        val innerOutline = shape.createOutline(inner, layoutDirection, this)
                        val causticAlpha = ((if (dark) 0.16f else 0.28f) * rim).coerceIn(0f, 0.36f)
                        translate(left = inset, top = inset) {
                            drawOutline(
                                outline = innerOutline,
                                brush = Brush.linearGradient(
                                    colorStops = arrayOf(
                                        0.0f to Color.Transparent,
                                        0.6f to Color.Transparent,
                                        1.0f to Color.White.copy(alpha = causticAlpha),
                                    ),
                                    start = Offset.Zero,
                                    end = Offset(inner.width, inner.height),
                                ),
                                style = Stroke(width = (strokePx * 0.7f).coerceAtLeast(0.75f)),
                            )
                        }
                    }
                },
        )
    }
}

@Composable
private fun GlassProgressTrackImpl(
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
    val glass = rememberLiquidGlassParams()
    val dark = scheme.surface.luminance() < 0.5f
    val clamped = progress.coerceIn(0f, 1f)
    val extra = if (threshold != null || marker != null) 8.dp else 0.dp
    val trackTint = lerp(trackColor, if (dark) scheme.surfaceContainerHighest else Color.White, if (dark) 0.20f else 0.36f)
    val trackAlpha = if (dark) 0.44f else 0.56f
    val liquidStart = lerp(color, Color.White, if (dark) 0.06f else 0.12f)
    val liquidTip = lerp(color, Color.White, if (dark) 0.20f else 0.16f)
    val tickInk = if (dark) Color.White.copy(alpha = 0.94f) else scheme.onSurface.copy(alpha = 0.84f)

    Canvas(modifier.fillMaxWidth().height(height + extra)) {
        val h = height.toPx()
        if (size.width <= 1f || h <= 1f) return@Canvas
        val top = (size.height - h) / 2f
        val r = h * 0.5f
        val radius = CornerRadius(r, r)

        // Translucent frosted glass capsule track
        drawRoundRect(
            brush = Brush.verticalGradient(
                colors = listOf(
                    trackTint.copy(alpha = (trackAlpha + 0.10f).coerceAtMost(0.85f)),
                    trackTint.copy(alpha = trackAlpha),
                ),
                startY = top,
                endY = top + h,
            ),
            topLeft = Offset(0f, top),
            size = Size(size.width, h),
            cornerRadius = radius,
        )

        // Luminous filled liquid bar with glossy white top highlight streak (25% alpha)
        val rawFillW = (size.width * clamped).coerceIn(0f, size.width)
        if (rawFillW > 0.5f) {
            val fillW = rawFillW.coerceAtLeast(min(h, size.width))
            drawRoundRect(
                brush = Brush.horizontalGradient(
                    colors = listOf(liquidStart.copy(alpha = 0.90f), color, liquidTip),
                    startX = 0f,
                    endX = fillW.coerceAtLeast(1f),
                ),
                topLeft = Offset(0f, top),
                size = Size(fillW, h),
                cornerRadius = radius,
            )
            val streakInsetX = (h * 0.22f).coerceAtMost(fillW * 0.25f)
            val streakW = (fillW - streakInsetX * 2f).coerceAtLeast(0f)
            val streakH = (h * 0.38f).coerceAtLeast(1f)
            if (streakW > 1f) {
                drawRoundRect(
                    brush = Brush.verticalGradient(
                        colors = listOf(
                            Color.White.copy(alpha = 0.25f),
                            Color.White.copy(alpha = 0.05f),
                            Color.Transparent,
                        ),
                        startY = top + h * 0.08f,
                        endY = top + h * 0.08f + streakH,
                    ),
                    topLeft = Offset(streakInsetX, top + h * 0.08f),
                    size = Size(streakW, streakH),
                    cornerRadius = CornerRadius(streakH * 0.5f, streakH * 0.5f),
                )
            }
        }

        // Subtle glass rim around the capsule track
        val rimAlpha = ((if (dark) 0.34f else 0.72f) * glass.rim).coerceIn(0.10f, 0.88f)
        if (!dark) {
            drawRoundRect(
                color = Color.Black.copy(alpha = 0.07f),
                topLeft = Offset(0f, top),
                size = Size(size.width, h),
                cornerRadius = radius,
                style = Stroke(width = 0.85.dp.toPx()),
            )
        }
        drawRoundRect(
            brush = Brush.verticalGradient(
                colors = listOf(
                    Color.White.copy(alpha = rimAlpha),
                    Color.White.copy(alpha = (rimAlpha * 0.16f).coerceIn(0f, 0.25f)),
                    Color.White.copy(alpha = (rimAlpha * 0.42f).coerceIn(0f, 0.55f)),
                ),
                startY = top,
                endY = top + h,
            ),
            topLeft = Offset(0f, top),
            size = Size(size.width, h),
            cornerRadius = radius,
            style = Stroke(width = 0.9.dp.toPx()),
        )

        // Crisp glass threshold tick
        threshold?.let { t ->
            val padX = 2.dp.toPx()
            val x = (size.width * t.coerceIn(0f, 1f)).coerceIn(padX, (size.width - padX).coerceAtLeast(padX))
            val cap = 1.5.dp.toPx()
            drawLine(haloColor.copy(alpha = 0.88f), Offset(x, cap), Offset(x, size.height - cap), 5.5.dp.toPx(), StrokeCap.Round)
            drawLine(tickInk, Offset(x, cap), Offset(x, size.height - cap), 2.4.dp.toPx(), StrokeCap.Round)
            drawLine(
                color = Color.White.copy(alpha = if (dark) 0.65f else 0.78f),
                start = Offset(x - 0.35.dp.toPx(), cap + 0.5.dp.toPx()),
                end = Offset(x - 0.35.dp.toPx(), size.height - cap - 0.5.dp.toPx()),
                strokeWidth = 0.9.dp.toPx(),
                cap = StrokeCap.Round,
            )
        }

        // Crisp glass bead marker
        marker?.let { m ->
            val rad = 4.dp.toPx()
            val cx = (size.width * m.coerceIn(0f, 1f)).coerceIn(r, (size.width - r).coerceAtLeast(r))
            val cy = size.height * 0.5f
            drawCircle(haloColor.copy(alpha = 0.88f), rad + 1.8.dp.toPx(), Offset(cx, cy))
            drawCircle(tickInk, rad, Offset(cx, cy))
            drawCircle(Color.White.copy(alpha = 0.85f), rad * 0.36f, Offset(cx - rad * 0.28f, cy - rad * 0.28f))
        }
    }
}

@Composable
private fun GlassSegmentedChromeImpl(
    modifier: Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val glass = rememberLiquidGlassParams()
    val dark = scheme.surface.luminance() < 0.5f
    val pillShape = design.shapes.pill
    val trackTint = if (dark) scheme.surfaceContainerHigh else Color.White
    val trackAlpha = (glass.tint + if (dark) 0.16f else 0.28f).coerceIn(0.24f, 0.66f)
    val specularBorder = if (dark) {
        Color.White.copy(alpha = (0.18f * glass.rim).coerceIn(0.08f, 0.26f))
    } else {
        scheme.outlineVariant.copy(alpha = 0.42f)
    }

    GlassLensBackdrop(
        shape = pillShape,
        tintColor = trackTint,
        tintAlpha = trackAlpha,
        params = glass,
        modifier = modifier,
        lensBoost = 0.03f,
        refractionScale = 0.85f,
        blurScale = 0.90f,
        rimScale = 1.15f,
        borderColor = specularBorder,
        contentAlignment = Alignment.Center,
        contentPadding = PaddingValues(4.dp),
        dark = dark,
        content = content,
    )
}

@Composable
private fun GlassSegmentedPillImpl(
    modifier: Modifier,
    fill: Color,
    borderColor: Color?,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val glass = rememberLiquidGlassParams()
    val dark = scheme.surface.luminance() < 0.5f
    val pillShape = design.shapes.pill
    val borderScale = design.config.borderScale.coerceIn(0.6f, 1.8f)

    // Travel verb: luminous glossy glass lens pill gliding inside the frosted track
    val baseAlpha = (0.76f + glass.tint * 0.14f).coerceIn(0.76f, 0.90f)
    val tintAlpha = if (fill.alpha < 0.95f) (fill.alpha * baseAlpha).coerceIn(0f, baseAlpha) else baseAlpha
    val tintColor = if (fill.alpha > 0.005f) fill.copy(alpha = 1f) else Color.Transparent
    val elevationDp = 3f * design.config.shadowScale
    val rim = (glass.rim * 1.25f).coerceIn(0.25f, 1.4f)

    val pillModifier = modifier.then(
        if (elevationDp > 0.2f) {
            Modifier.graphicsLayer {
                shadowElevation = elevationDp.dp.toPx()
                this.shape = pillShape
                clip = false
            }
        } else {
            Modifier
        },
    )

    GlassLensBackdrop(
        shape = pillShape,
        tintColor = tintColor,
        tintAlpha = tintAlpha,
        params = glass,
        modifier = pillModifier,
        lensBoost = 0.10f,
        refractionScale = 1.20f,
        blurScale = 0.35f,
        rimScale = 1.30f,
        borderColor = borderColor,
        contentAlignment = Alignment.Center,
        dark = dark,
    ) {
        Box(
            Modifier
                .matchParentSize()
                .drawBehind {
                    if (size.width <= 2f || size.height <= 2f) return@drawBehind
                    val outline = pillShape.createOutline(size, layoutDirection, this)
                    drawOutline(
                        outline = outline,
                        brush = Brush.verticalGradient(
                            colors = listOf(
                                Color.White.copy(alpha = ((if (dark) 0.24f else 0.40f) * rim).coerceIn(0f, 0.48f)),
                                Color.Transparent,
                            ),
                            startY = 0f,
                            endY = size.height * 0.52f,
                        ),
                    )
                    val tlAlpha = ((if (dark) 0.50f else 0.88f) * rim).coerceIn(0f, 0.94f)
                    val brAlpha = ((if (dark) 0.24f else 0.48f) * rim).coerceIn(0f, 0.68f)
                    drawOutline(
                        outline = outline,
                        brush = Brush.linearGradient(
                            colorStops = arrayOf(
                                0.0f to Color.White.copy(alpha = tlAlpha),
                                0.44f to Color.White.copy(alpha = (tlAlpha * 0.14f).coerceIn(0f, 0.26f)),
                                1.0f to Color.White.copy(alpha = brAlpha),
                            ),
                            start = Offset.Zero,
                            end = Offset(size.width, size.height),
                        ),
                        style = Stroke(width = (1.2.dp.toPx() * borderScale).coerceAtLeast(1f)),
                    )
                },
        )
    }
}

@Composable
private fun GlassSwitchImpl(
    checked: Boolean,
    onCheckedChange: ((Boolean) -> Unit)?,
    modifier: Modifier,
    enabled: Boolean,
) {
        val scheme = MaterialTheme.colorScheme
        val glass = rememberLiquidGlassParams()
        val reduced = isReducedMotion()
        val haptics = rememberHaptics()
        val density = LocalDensity.current
        val scope = rememberCoroutineScope()
        val dark = scheme.surface.luminance() < 0.5f

        val latestChecked by rememberUpdatedState(checked)
        val latestOnChange by rememberUpdatedState(onCheckedChange)
        val interactive = enabled && onCheckedChange != null

        val interactionSource = remember { MutableInteractionSource() }
        val pressed by interactionSource.collectIsPressedAsState()
        var dragging by remember { mutableStateOf(false) }

        val progress = remember { Animatable(if (checked) 1f else 0f) }
        LaunchedEffect(checked) {
            if (!dragging) {
                progress.animateTo(
                    targetValue = if (checked) 1f else 0f,
                    animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.68f, stiffness = 560f),
                )
            }
        }

        val trackW = 58.dp
        val trackH = 32.dp
        val pad = 3.dp
        val crossing = abs(progress.value - 0.5f) < 0.42f
        val lensActive = interactive && (pressed || dragging || crossing)

        // Flip verb: knob swells into a wider clear refracting glass lens while pressed or crossing
        val lensFactor by animateFloatAsState(
            targetValue = if (lensActive) 1f else 0f,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.64f, stiffness = 540f),
            label = "glass.switch.lens",
        )
        val thumbW = lerpDp(26.dp, 36.dp, lensFactor)
        val thumbH = lerpDp(26.dp, 29.dp, lensFactor)
        val trackTint by animateColorAsState(
            targetValue = if (progress.value >= 0.5f) {
                scheme.primary
            } else {
                if (dark) scheme.surfaceContainerHighest else scheme.outlineVariant
            },
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.85f, stiffness = 480f),
            label = "glass.switch.track",
        )

        val maxTravelPx = with(density) { (trackW - pad * 2 - thumbW).toPx().coerceAtLeast(1f) }
        val trackTapToggle = {
            if (interactive) {
                val next = !latestChecked
                haptics.toggle(next)
                latestOnChange?.invoke(next)
            }
        }

        GlassLensBackdrop(
            shape = CircleShape,
            tintColor = trackTint,
            tintAlpha = if (progress.value >= 0.5f) 0.72f else if (dark) 0.44f else 0.52f,
            params = glass,
            modifier = modifier
                .size(width = trackW, height = trackH)
                .graphicsLayer { alpha = if (enabled) 1f else 0.45f }
                .clickable(
                    interactionSource = interactionSource,
                    indication = null,
                    enabled = interactive,
                    role = Role.Switch,
                    onClick = trackTapToggle,
                )
                .pointerInput(interactive) {
                    if (!interactive) return@pointerInput
                    detectHorizontalDragGestures(
                        onDragStart = { dragging = true },
                        onDragEnd = {
                            dragging = false
                            val next = progress.value >= 0.5f
                            scope.launch {
                                progress.animateTo(
                                    if (next) 1f else 0f,
                                    if (reduced) tween(1) else spring(dampingRatio = 0.68f, stiffness = 560f),
                                )
                            }
                            if (next != latestChecked) {
                                haptics.toggle(next)
                                latestOnChange?.invoke(next)
                            }
                        },
                        onDragCancel = {
                            dragging = false
                            scope.launch {
                                progress.animateTo(
                                    if (latestChecked) 1f else 0f,
                                    if (reduced) tween(1) else spring(dampingRatio = 0.68f, stiffness = 560f),
                                )
                            }
                        },
                    ) { change, dragAmount ->
                        change.consume()
                        val travel = with(density) { (trackW - pad * 2 - 26.dp).toPx().coerceAtLeast(1f) }
                        scope.launch {
                            progress.snapTo((progress.value + dragAmount / travel).coerceIn(0f, 1f))
                        }
                    }
                },
            lensBoost = 0.03f,
            blurScale = 0.75f,
            rimScale = 0.9f,
            contentAlignment = Alignment.CenterStart,
            dark = dark,
        ) {
            val offsetPx = (progress.value * maxTravelPx).roundToInt()
            val knobAlpha = (0.94f - lensFactor * 0.68f).coerceIn(0.20f, 0.94f)
            Box(
                Modifier
                    .padding(horizontal = pad)
                    .offset { IntOffset(offsetPx, 0) }
                    .size(width = thumbW, height = thumbH)
                    .graphicsLayer {
                        shadowElevation = (3f + 4f * lensFactor).dp.toPx()
                        shape = CircleShape
                        clip = false
                    },
            ) {
                GlassLensBackdrop(
                    shape = CircleShape,
                    tintColor = Color.White,
                    tintAlpha = knobAlpha,
                    params = glass,
                    modifier = Modifier.fillMaxSize(),
                    lensBoost = 0.06f + 0.10f * lensFactor,
                    refractionScale = 0.8f + 0.65f * lensFactor,
                    blurScale = (0.5f - 0.35f * lensFactor).coerceAtLeast(0.1f),
                    rimScale = 1.0f + 0.45f * lensFactor,
                    dark = dark,
                ) {}
            }
        }
    }

@Composable
private fun GlassSliderImpl(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier,
    valueRange: ClosedFloatingPointRange<Float>,
    enabled: Boolean,
    onValueChangeFinished: (() -> Unit)?,
) {
        val scheme = MaterialTheme.colorScheme
        val glass = rememberLiquidGlassParams()
        val reduced = isReducedMotion()
        val density = LocalDensity.current
        val dark = scheme.surface.luminance() < 0.5f

        val latestRange by rememberUpdatedState(valueRange)
        val latestOnChange by rememberUpdatedState(onValueChange)
        val latestOnFinished by rememberUpdatedState(onValueChangeFinished)

        var trackWidthPx by remember { mutableFloatStateOf(1f) }
        var active by remember { mutableStateOf(false) }

        val span = (valueRange.endInclusive - valueRange.start)
        val fraction = if (span > 0f) ((value - valueRange.start) / span).coerceIn(0f, 1f) else 0f

        // Slide verb: glass thumb widens into a clear magnifying lens while dragged
        val lensFactor by animateFloatAsState(
            targetValue = if (active && enabled) 1f else 0f,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.65f, stiffness = 520f),
            label = "glass.slider.lens",
        )
        val thumbW = lerpDp(28.dp, 40.dp, lensFactor)
        val thumbH = lerpDp(22.dp, 28.dp, lensFactor)
        val thumbHalfPx = with(density) { (thumbW * 0.5f).toPx() }
        val maxThumbHalfPx = with(density) { 20.dp.toPx() }

        fun dispatchForX(x: Float) {
            val usable = (trackWidthPx - maxThumbHalfPx * 2f).coerceAtLeast(1f)
            val norm = ((x - maxThumbHalfPx) / usable).coerceIn(0f, 1f)
            val range = latestRange
            val next = range.start + norm * (range.endInclusive - range.start)
            latestOnChange(next.coerceIn(range.start, range.endInclusive))
        }

        Box(
            modifier = modifier
                .fillMaxWidth()
                .height(40.dp)
                .graphicsLayer { alpha = if (enabled) 1f else 0.45f }
                .onSizeChanged { trackWidthPx = it.width.toFloat().coerceAtLeast(1f) }
                .pointerInput(enabled) {
                    if (!enabled) return@pointerInput
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        down.consume()
                        active = true
                        dispatchForX(down.position.x)
                        try {
                            drag(down.id) { change ->
                                change.consume()
                                dispatchForX(change.position.x)
                            }
                        } finally {
                            active = false
                            latestOnFinished?.invoke()
                        }
                    }
                },
            contentAlignment = Alignment.CenterStart,
        ) {
            // Sleek frosted glass track with glowing active fill
            val trackBg = if (dark) scheme.surfaceContainerHighest.copy(alpha = 0.55f) else scheme.outlineVariant.copy(alpha = 0.45f)
            val activeGlow = scheme.primary
            Canvas(
                Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp)
                    .height(8.dp),
            ) {
                val r = CornerRadius(size.height * 0.5f, size.height * 0.5f)
                drawRoundRect(color = trackBg, cornerRadius = r)
                val fillW = (size.width * fraction).coerceIn(0f, size.width)
                if (fillW > 0.5f) {
                    drawRoundRect(
                        brush = Brush.horizontalGradient(
                            colors = listOf(activeGlow.copy(alpha = 0.85f), activeGlow),
                            endX = fillW.coerceAtLeast(1f),
                        ),
                        size = Size(fillW, size.height),
                        cornerRadius = r,
                    )
                }
                drawRoundRect(
                    brush = Brush.verticalGradient(
                        colors = listOf(
                            Color.White.copy(alpha = if (dark) 0.25f else 0.55f),
                            Color.Transparent,
                        ),
                    ),
                    cornerRadius = r,
                    style = Stroke(width = 0.8.dp.toPx()),
                )
            }

            // Magnifying glass thumb pill
            val usablePx = (trackWidthPx - maxThumbHalfPx * 2f).coerceAtLeast(1f)
            val centerPx = maxThumbHalfPx + fraction * usablePx
            val leftPx = (centerPx - thumbHalfPx).roundToInt()
            val thumbTintAlpha = (0.88f - lensFactor * 0.66f).coerceIn(0.18f, 0.88f)
            Box(
                Modifier
                    .offset { IntOffset(leftPx, 0) }
                    .size(width = thumbW, height = thumbH)
                    .graphicsLayer {
                        shadowElevation = (4f + 5f * lensFactor).dp.toPx()
                        shape = CircleShape
                        clip = false
                    },
            ) {
                GlassLensBackdrop(
                    shape = CircleShape,
                    tintColor = Color.White,
                    tintAlpha = thumbTintAlpha,
                    params = glass,
                    modifier = Modifier.fillMaxSize(),
                    lensBoost = 0.06f + 0.12f * lensFactor,
                    refractionScale = 0.9f + 0.55f * lensFactor,
                    blurScale = (0.45f - 0.30f * lensFactor).coerceAtLeast(0.10f),
                    rimScale = 1.1f + 0.45f * lensFactor,
                    dark = dark,
                ) {}
            }
        }
    }

@Composable
private fun GlassSlideToConfirmImpl(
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
        val glass = rememberLiquidGlassParams()
        val reduced = isReducedMotion()
        val haptics = rememberHaptics()
        val density = LocalDensity.current
        val scope = rememberCoroutineScope()
        val dark = scheme.surface.luminance() < 0.5f

        val progress = remember { Animatable(if (confirmed) 1f else 0f) }
        var dragging by remember { mutableStateOf(false) }
        var crossedThreshold by remember { mutableStateOf(false) }
        var trackWidthPx by remember { mutableFloatStateOf(1f) }
        val latestOnConfirm by rememberUpdatedState(onConfirm)

        LaunchedEffect(confirmed) {
            if (!dragging) {
                progress.animateTo(
                    targetValue = if (confirmed) 1f else 0f,
                    animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.78f, stiffness = 560f),
                )
            }
        }

        val lensFactor by animateFloatAsState(
            targetValue = if (dragging && enabled && !confirmed) 1f else 0f,
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.64f, stiffness = 520f),
            label = "glass.slide.lens",
        )

        val thumbW = lerpDp(46.dp, 56.dp, lensFactor)
        val thumbH = 46.dp
        val pad = 4.dp
        val thumbPx = with(density) { thumbW.toPx() }
        val padPx = with(density) { pad.toPx() }
        val pillShape = design.shapes.pill

        val trackTint by animateColorAsState(
            targetValue = if (confirmed) {
                tones.success.subtle
            } else {
                if (dark) scheme.surfaceContainerHigh else Color.White
            },
            animationSpec = if (reduced) tween(1) else spring(dampingRatio = 0.85f, stiffness = 480f),
            label = "glass.slide.track",
        )
        val accentColor by animateColorAsState(
            targetValue = if (confirmed || progress.value >= 0.82f) tones.success.base else scheme.primary,
            animationSpec = if (reduced) tween(1) else tween(120),
            label = "glass.slide.accent",
        )

        GlassLensBackdrop(
            shape = pillShape,
            tintColor = trackTint,
            tintAlpha = if (confirmed) 0.65f else (0.28f + glass.tint * 0.25f).coerceIn(0.28f, 0.64f),
            params = glass,
            modifier = modifier
                .fillMaxWidth()
                .height(54.dp)
                .graphicsLayer { alpha = if (enabled || confirmed) 1f else 0.45f }
                .onSizeChanged { trackWidthPx = it.width.toFloat().coerceAtLeast(1f) },
            lensBoost = 0.04f,
            rimScale = 1.05f,
            contentAlignment = Alignment.Center,
            dark = dark,
        ) {
            // Progressive luminous wake trailing behind the sliding glass lens
            Box(
                Modifier
                    .fillMaxSize()
                    .drawBehind {
                        val p = progress.value.coerceIn(0f, 1f)
                        if (p > 0.01f) {
                            val wakeW = (padPx + thumbPx * 0.5f + p * (size.width - thumbPx - padPx * 2f))
                                .coerceIn(0f, size.width)
                            val r = CornerRadius(size.height * 0.5f, size.height * 0.5f)
                            drawRoundRect(
                                brush = Brush.horizontalGradient(
                                    colors = listOf(
                                        accentColor.copy(alpha = 0.16f + 0.20f * p),
                                        accentColor.copy(alpha = 0.34f + 0.22f * p),
                                    ),
                                    endX = wakeW.coerceAtLeast(1f),
                                ),
                                size = Size(wakeW, size.height),
                                cornerRadius = r,
                            )
                        }
                    },
            )

            Text(
                text = if (confirmed) confirmedLabel else label,
                style = MaterialTheme.typography.labelLarge,
                color = if (confirmed) tones.success.onSubtle else scheme.onSurface,
                maxLines = 1,
                modifier = Modifier.graphicsLayer {
                    alpha = if (confirmed) 1f else (1f - progress.value * 0.65f).coerceIn(0.30f, 1f)
                },
            )

            val travelPx = (trackWidthPx - thumbPx - padPx * 2f).coerceAtLeast(1f)
            val thumbTintAlpha = if (confirmed) {
                0.84f
            } else {
                (0.76f - lensFactor * 0.32f).coerceIn(0.36f, 0.84f)
            }

            // Drag verb: refracting glass lens thumb that glows and swells while sliding
            Box(
                Modifier
                    .align(Alignment.CenterStart)
                    .padding(pad)
                    .offset { IntOffset((progress.value * travelPx).roundToInt(), 0) }
                    .size(width = thumbW, height = thumbH)
                    .graphicsLayer {
                        shadowElevation = (4f + 6f * lensFactor).dp.toPx()
                        shape = pillShape
                        clip = false
                    }
                    .pointerInput(enabled, confirmed) {
                        if (!enabled || confirmed) return@pointerInput
                        detectHorizontalDragGestures(
                            onDragStart = {
                                dragging = true
                                crossedThreshold = false
                            },
                            onDragEnd = {
                                dragging = false
                                scope.launch {
                                    if (progress.value >= 0.82f) {
                                        haptics.confirm()
                                        progress.animateTo(
                                            1f,
                                            if (reduced) tween(1) else spring(dampingRatio = 0.78f, stiffness = 700f),
                                        )
                                        latestOnConfirm()
                                    } else {
                                        progress.animateTo(
                                            0f,
                                            if (reduced) tween(1) else spring(dampingRatio = 0.72f, stiffness = 520f),
                                        )
                                    }
                                }
                            },
                            onDragCancel = {
                                dragging = false
                                scope.launch {
                                    progress.animateTo(
                                        0f,
                                        if (reduced) tween(1) else spring(dampingRatio = 0.72f, stiffness = 520f),
                                    )
                                }
                            },
                        ) { change, dragAmount ->
                            change.consume()
                            val currentTravel = (trackWidthPx - thumbPx - padPx * 2f).coerceAtLeast(1f)
                            val next = (progress.value + dragAmount / currentTravel).coerceIn(0f, 1f)
                            if (next >= 0.82f && !crossedThreshold) {
                                crossedThreshold = true
                                haptics.threshold()
                            } else if (next < 0.78f && crossedThreshold) {
                                crossedThreshold = false
                            }
                            scope.launch { progress.snapTo(next) }
                        }
                    },
            ) {
                GlassLensBackdrop(
                    shape = pillShape,
                    tintColor = accentColor,
                    tintAlpha = thumbTintAlpha,
                    params = glass,
                    modifier = Modifier.fillMaxSize(),
                    lensBoost = 0.06f + 0.10f * lensFactor,
                    refractionScale = 1.0f + 0.45f * lensFactor,
                    blurScale = (0.45f - 0.25f * lensFactor).coerceAtLeast(0.15f),
                    rimScale = 1.2f + 0.35f * lensFactor,
                    contentAlignment = Alignment.Center,
                    dark = dark,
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
    }

object LiquidGlassNavBarRenderer : NavBarRenderer {
    override val id = LIQUID_GLASS_ID
    override val label = "Glass Lens"
    override val needsBackdrop = true
    override val params = LiquidGlassThemeParams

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
        val design = LocalDesign.current
        val glass = rememberLiquidGlassParams()
        val density = LocalDensity.current
        val dark = scheme.surface.luminance() < 0.5f

        val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)
        val barShape = design.shapes.pill
        val cornerScale = design.config.cornerScale

        val barTint = if (dark) scheme.surfaceContainerHigh else Color.White
        val barTintAlpha = (glass.tint + if (dark) 0.14f else 0.24f).coerceIn(0.20f, 0.66f)
        // Clear luminous magnifying lens so active labels stay crisp on both monochrome (Graphite) and colored palettes.
        val lensTint = if (dark) Color.White else lerp(Color.White, scheme.primary, 0.08f)
        val lensTintAlpha = if (dark) 0.18f else 0.56f
        val activeTint = if (dark) scheme.onSurface else scheme.primary
        val inactiveTint = scheme.onSurfaceVariant.copy(alpha = if (dark) 0.85f else 0.88f)

        val latestPosition by rememberUpdatedState(position)
        val latestLift by rememberUpdatedState(lift)
        val latestVelocity by rememberUpdatedState(dragVelocity)

        var barRootPos by remember { mutableStateOf(Offset.Zero) }
        var barSize by remember { mutableStateOf(IntSize.Zero) }

        val padPx = with(density) { FloatingNavBarPad.toPx() }
        val shadowDp = (12f * design.config.shadowScale).coerceAtLeast(0f).dp

        // Travel verb: floating refracting glass bar + moving magnifying clear lens pill
        Box(
            modifier = modifier
                .padding(horizontal = 12.dp)
                .widthIn(max = maxWidth)
                .fillMaxWidth()
                .height(FloatingNavBarHeight)
                .graphicsLayer {
                    shadowElevation = shadowDp.toPx()
                    shape = barShape
                    clip = false
                }
                .onGloballyPositioned { coords ->
                    if (!coords.isAttached) return@onGloballyPositioned
                    val nextPos = coords.positionInRoot()
                    if (nextPos != barRootPos) barRootPos = nextPos
                    if (coords.size != barSize) barSize = coords.size
                },
        ) {
            GlassLensBackdrop(
                shape = barShape,
                tintColor = barTint,
                tintAlpha = barTintAlpha,
                params = glass,
                modifier = Modifier
                    .fillMaxSize()
                    .then(trackModifier),
                lensBoost = 0.03f,
                refractionScale = 0.85f,
                blurScale = 1.0f,
                rimScale = 1.0f,
                dark = dark,
                rootPositionOverride = { barRootPos },
            ) {
                Box(Modifier.fillMaxSize()) {
                    // Moving clear magnifying lens pill behind the tab icons
                    if (barSize.width > 4 && barSize.height > 4) {
                        val trackW = (barSize.width - padPx * 2f).coerceAtLeast(1f)
                        val trackH = (barSize.height - padPx * 2f).coerceAtLeast(1f)
                        val slotW = trackW / tabs.size
                        val lensWidthDp = with(density) { slotW.toDp() }
                        val lensHeightDp = with(density) { trackH.toDp() }

                        fun computeLensLeft(pos: Float, liftNow: Float, vel: Float): Pair<Float, Pair<Float, Float>> {
                            val frac = abs(pos - pos.roundToInt()) * 2f
                            val speedStretch = (abs(vel) * 3.0f).coerceIn(0f, 1f)
                            val stretchX = maxOf(frac * 0.18f, speedStretch * 0.22f) + liftNow * 0.08f
                            val stretchY = liftNow * 0.14f + frac * 0.03f
                            val centerX = padPx + (pos + 0.5f) * slotW
                            val scaledW = slotW * (1f + stretchX)
                            val minCenter = padPx * (1f - 0.35f * liftNow) + scaledW * 0.5f
                            val maxCenter = (barSize.width - padPx * (1f - 0.35f * liftNow) - scaledW * 0.5f)
                                .coerceAtLeast(minCenter)
                            val clampedCenter = centerX.coerceIn(minCenter, maxCenter)
                            return (clampedCenter - slotW * 0.5f) to (stretchX to stretchY)
                        }

                        GlassLensBackdrop(
                            shape = barShape,
                            tintColor = lensTint,
                            tintAlpha = lensTintAlpha,
                            params = glass,
                            modifier = Modifier
                                .size(width = lensWidthDp, height = lensHeightDp)
                                .graphicsLayer {
                                    val count = tabs.size
                                    val pos = latestPosition().coerceIn(0f, (count - 1).toFloat())
                                    val liftNow = latestLift().coerceIn(0f, 1.5f)
                                    val (left, stretches) = computeLensLeft(pos, liftNow, latestVelocity())
                                    translationX = left
                                    translationY = padPx
                                    scaleX = 1f + stretches.first
                                    scaleY = 1f + stretches.second
                                },
                            lensBoost = 0.12f,
                            refractionScale = 1.25f,
                            blurScale = 0.28f,
                            rimScale = 1.25f,
                            dark = dark,
                            rootPositionOverride = {
                                val count = tabs.size
                                val pos = latestPosition().coerceIn(0f, (count - 1).toFloat())
                                val liftNow = latestLift().coerceIn(0f, 1.5f)
                                val (left, _) = computeLensLeft(pos, liftNow, latestVelocity())
                                Offset(barRootPos.x + left, barRootPos.y + padPx)
                            },
                        ) {}
                    }

                    // Crisp labels & icons using SharedNavItem
                    Row(
                        Modifier
                            .fillMaxSize()
                            .padding(FloatingNavBarPad),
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
                                modifier = Modifier
                                    .weight(1f)
                                    .fillMaxHeight()
                                    .then(itemModifier(index, feature)),
                            )
                        }
                    }

                    // Dynamic specular caustic highlight sweeping across the lens during lift/travel
                    Box(
                        Modifier
                            .fillMaxSize()
                            .drawBehind {
                                val count = tabs.size
                                if (count <= 0 || size.width <= 4f || size.height <= 4f) return@drawBehind
                                val pad = FloatingNavBarPad.toPx()
                                val trackW = (size.width - pad * 2f).coerceAtLeast(1f)
                                val trackH = (size.height - pad * 2f).coerceAtLeast(1f)
                                val pos = latestPosition().coerceIn(0f, (count - 1).toFloat())
                                val slotW = trackW / count
                                val liftNow = latestLift().coerceIn(0f, 1.5f)
                                val frac = abs(pos - pos.roundToInt()) * 2f
                                val speedStretch = (abs(latestVelocity()) * 3.0f).coerceIn(0f, 1f)
                                val stretch = maxOf(frac * 0.18f, speedStretch * 0.22f) + liftNow * 0.08f

                                val pillW = (slotW * (1f + stretch)).coerceAtMost(trackW)
                                val pillH = (trackH * (1f + liftNow * 0.14f + frac * 0.03f)).coerceAtMost(size.height - 2f)
                                val centerX = pad + (pos + 0.5f) * slotW
                                val minLeft = pad * (1f - 0.35f * liftNow)
                                val maxLeft = (size.width - minLeft - pillW).coerceAtLeast(minLeft)
                                val left = (centerX - pillW * 0.5f).coerceIn(minLeft, maxLeft)
                                val top = (size.height - pillH) * 0.5f
                                val r = (pillH * 0.5f) * cornerScale.coerceIn(0f, 1f)
                                val radius = CornerRadius(r, r)

                                val activeMotion = maxOf(liftNow, frac * 0.8f, speedStretch * 0.6f)
                                val glossAlpha = ((0.06f + 0.14f * activeMotion) * glass.rim).coerceIn(0f, 0.24f)
                                if (glossAlpha > 0.005f) {
                                    drawRoundRect(
                                        brush = Brush.verticalGradient(
                                            colors = listOf(Color.White.copy(alpha = glossAlpha), Color.Transparent),
                                            startY = top,
                                            endY = top + pillH * 0.55f,
                                        ),
                                        topLeft = Offset(left, top),
                                        size = Size(pillW, pillH),
                                        cornerRadius = radius,
                                    )
                                }

                                val rimAlpha = ((if (dark) 0.28f else 0.65f) + activeMotion * 0.28f) * glass.rim
                                if (rimAlpha > 0.01f) {
                                    drawRoundRect(
                                        brush = Brush.linearGradient(
                                            colorStops = arrayOf(
                                                0.0f to Color.White.copy(alpha = rimAlpha.coerceIn(0f, 0.92f)),
                                                0.48f to Color.White.copy(alpha = (rimAlpha * 0.12f).coerceIn(0f, 0.3f)),
                                                1.0f to Color.White.copy(alpha = (rimAlpha * 0.52f).coerceIn(0f, 0.7f)),
                                            ),
                                            start = Offset(left, top),
                                            end = Offset(left + pillW, top + pillH),
                                        ),
                                        topLeft = Offset(left, top),
                                        size = Size(pillW, pillH),
                                        cornerRadius = radius,
                                        style = Stroke(width = (1.dp + (activeMotion * 0.45f).dp).toPx()),
                                    )
                                }
                            },
                    )
                }
            }
        }
    }
}

private data class GlassControlStyle(
    val tintColor: Color,
    val tintAlpha: Float,
    val contentColor: Color,
    val rimScale: Float,
)
