package vitapmate.themes.nothing

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppPalette
import vitapmate.ui.AppTheme
import vitapmate.ui.ButtonSize
import vitapmate.ui.Feature
import vitapmate.ui.FloatingNavBarHeight
import vitapmate.ui.FloatingNavBarPad
import vitapmate.ui.Tone
import vitapmate.ui.system.ActionPhase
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
import vitapmate.ui.system.SharedNavItem
import vitapmate.ui.system.SurfaceRenderer
import vitapmate.ui.system.SurfaceRole
import vitapmate.ui.system.ThemePack
import vitapmate.ui.system.ThemePalette
import vitapmate.ui.system.ThemeParam
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.roundToInt

private const val NOTHING_ID = "nothing"
private const val NOTHING_DOT_ID = "nothing_dot"
private const val NOTHING_GLYPH_ID = "nothing_glyph"
private const val NOTHING_DOCK_ID = "nothing_dock"
internal const val NOTHING_MATRIX_ID = "nothing_matrix"
private const val NOTHING_MONO_ID = "nothing_mono"

internal val NothingParams = listOf(
    ThemeParam(key = PARAM_DOTS, label = "Perforated borders", default = DEFAULT_DOTS, min = 0f, max = 1f),
    ThemeParam(key = PARAM_RED, label = "Red LED accent", default = DEFAULT_RED, min = 0f, max = 1f),
    ThemeParam(key = PARAM_GLYPH, label = "Glyph pulse", default = DEFAULT_GLYPH, min = 0f, max = 1f),
)

/**
 * Dot-matrix industrial minimal pack: OLED black and ceramic white surfaces outlined by
 * perforated dot strokes, monochrome hardware pills, discrete LED progress dots and a single
 * Nothing Red status LED used sparingly as the only chromatic accent.
 */
object NothingPack : ThemePack {
    override val id = NOTHING_ID

    override val preset = DesignPreset(
        id = NOTHING_ID,
        label = "Nothing",
        tagline = "Dot-matrix monochrome with a single red LED",
        badge = "Dot",
        config = DesignConfig(
            presetId = NOTHING_ID,
            surfaceId = NOTHING_DOT_ID,
            controlsId = NOTHING_GLYPH_ID,
            navBarId = NOTHING_DOCK_ID,
            atmosphereId = NOTHING_MATRIX_ID,
            paletteId = NOTHING_MONO_ID,
            fontId = FONT_MONO,
            motionId = MOTION_SNAPPY,
            cornerScale = 1f,
            borderScale = 1f,
            shadowScale = 0.6f,
            atmosphereIntensity = 0.6f,
            params = mapOf(
                PARAM_DOTS to DEFAULT_DOTS,
                PARAM_RED to DEFAULT_RED,
                PARAM_GLYPH to DEFAULT_GLYPH,
            ),
        ),
        previewPrimary = Color.White,
        previewSurface = Color.Black,
        previewAccent = NothingRed,
        previewKind = PreviewKind.Flat,
    )

    override val surfaces = listOf(NothingDotSurfaceRenderer)
    override val controls = listOf(NothingGlyphControlRenderer)
    override val navBars = listOf(NothingDockNavBarRenderer)
    override val atmospheres = listOf(NothingMatrixAtmosphere)
    override val palettes = listOf(NothingMonoPalette)
}

private val NothingMonoPalette = ThemePalette(
    id = NOTHING_MONO_ID,
    label = "Monochrome Red",
    primarySwatch = Color(0xFF111113),
    accentSwatch = NothingRed,
    surfaceSwatch = Color(0xFFF3F3F0),
    resolve = ::resolveNothingMono,
)

private fun resolveNothingMono(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val scheme = if (!dark) {
        lightColorScheme(
            primary = Color(0xFF111113),
            onPrimary = Color(0xFFFFFFFF),
            primaryContainer = Color(0xFFE2E2DD),
            onPrimaryContainer = Color(0xFF111113),
            inversePrimary = Color(0xFFFFFFFF),
            secondary = Color(0xFF3E3E44),
            onSecondary = Color(0xFFFFFFFF),
            secondaryContainer = Color(0xFFE2E2DC),
            onSecondaryContainer = Color(0xFF141416),
            tertiary = NothingRed,
            onTertiary = Color(0xFFFFFFFF),
            tertiaryContainer = Color(0xFFFFDAD8),
            onTertiaryContainer = Color(0xFF410004),
            background = Color(0xFFEBEBE6),
            onBackground = Color(0xFF111113),
            surface = Color(0xFFEBEBE6),
            onSurface = Color(0xFF111113),
            surfaceVariant = Color(0xFFE2E2DC),
            onSurfaceVariant = Color(0xFF5D5D66),
            surfaceTint = Color(0xFF111113),
            inverseSurface = Color(0xFF111113),
            inverseOnSurface = Color(0xFFF3F3F0),
            error = Color(0xFFBA1A1A),
            onError = Color(0xFFFFFFFF),
            errorContainer = Color(0xFFFFDAD6),
            onErrorContainer = Color(0xFF410002),
            outline = Color(0xFF7D7D85),
            outlineVariant = Color(0xFFC4C4BE),
            scrim = Color(0xFF000000),
            surfaceBright = Color(0xFFFFFFFF),
            surfaceDim = Color(0xFFDDDDD6),
            surfaceContainerLowest = Color(0xFFFFFFFF),
            surfaceContainerLow = Color(0xFFF6F6F3),
            surfaceContainer = Color(0xFFECECE7),
            surfaceContainerHigh = Color(0xFFE3E3DD),
            surfaceContainerHighest = Color(0xFFDADAD3),
        )
    } else {
        // The background is OLED black either way; pure black only drops the card layers a notch.
        val low = if (pureBlack) Color(0xFF101013) else Color(0xFF131316)
        val mid = if (pureBlack) Color(0xFF151519) else Color(0xFF18181C)
        darkColorScheme(
            primary = Color(0xFFFFFFFF),
            onPrimary = Color(0xFF09090B),
            primaryContainer = Color(0xFF26262B),
            onPrimaryContainer = Color(0xFFFFFFFF),
            inversePrimary = Color(0xFF111113),
            secondary = Color(0xFFC8C8CE),
            onSecondary = Color(0xFF09090B),
            secondaryContainer = Color(0xFF232327),
            onSecondaryContainer = Color(0xFFE8E8EA),
            tertiary = NothingRed,
            onTertiary = Color(0xFFFFFFFF),
            tertiaryContainer = Color(0xFF3A0B0E),
            onTertiaryContainer = Color(0xFFFFD9DA),
            background = Color(0xFF000000),
            onBackground = Color(0xFFF2F2F2),
            surface = Color(0xFF000000),
            onSurface = Color(0xFFF2F2F2),
            surfaceVariant = Color(0xFF1B1B1F),
            onSurfaceVariant = Color(0xFF9A9AA4),
            surfaceTint = Color(0xFFFFFFFF),
            inverseSurface = Color(0xFFF3F3F0),
            inverseOnSurface = Color(0xFF111113),
            error = Color(0xFFFF5A5F),
            onError = Color(0xFF1A0002),
            errorContainer = Color(0xFF4A0E12),
            onErrorContainer = Color(0xFFFFDAD9),
            outline = Color(0xFF5A5A63),
            outlineVariant = Color(0xFF2A2A30),
            scrim = Color(0xFF000000),
            surfaceBright = Color(0xFF2A2A2F),
            surfaceDim = Color(0xFF000000),
            surfaceContainerLowest = Color(0xFF000000),
            surfaceContainerLow = low,
            surfaceContainer = mid,
            surfaceContainerHigh = Color(0xFF1B1B1F),
            surfaceContainerHighest = Color(0xFF242429),
        )
    }
    val accentTone = if (!dark) {
        Tone(base = scheme.primary, subtle = Color(0xFFE6E6E1), onSubtle = scheme.onPrimaryContainer)
    } else {
        Tone(base = scheme.primary, subtle = Color(0xFF1E1E22), onSubtle = scheme.onPrimaryContainer)
    }
    // Status tones lean toward the red LED, the palette's only hue.
    return scheme to AppPalette.fromSeed(scheme, dark, accentTone, NothingRed)
}

private fun cornerFor(role: SurfaceRole): Dp? = when (role) {
    SurfaceRole.TopBar, SurfaceRole.Sheet, SurfaceRole.Chip -> null
    SurfaceRole.Card, SurfaceRole.Tile, SurfaceRole.TilePrimary, SurfaceRole.Toast -> 22.dp
    SurfaceRole.Dialog -> 28.dp
    SurfaceRole.Panel, SurfaceRole.Input -> 16.dp
}

/** Dot alpha per role: stacked group rows get a lighter perforation so lists don't look busy. */
private fun perforationAlpha(role: SurfaceRole, dark: Boolean): Float = when (role) {
    SurfaceRole.TopBar -> 0f
    SurfaceRole.Panel -> if (dark) 0.20f else 0.16f
    SurfaceRole.TilePrimary -> 0.34f
    else -> if (dark) 0.34f else 0.28f
}

object NothingDotSurfaceRenderer : SurfaceRenderer {
    override val id = NOTHING_DOT_ID
    override val label = "Dot Matrix"
    override val params = NothingParams

    @Composable
    override fun containerShape(role: SurfaceRole, fallback: Shape): Shape {
        val shapes = LocalDesign.current.shapes
        if (role == SurfaceRole.Chip) return shapes.pill
        val base = cornerFor(role) ?: return fallback
        val radius = shapes.cornerRadius(base)
        return remember(radius) { RoundedCornerShape(radius) }
    }

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape {
        if (role != BadgeRole.Icon) return CircleShape
        val radius = LocalDesign.current.shapes.cornerRadius(14.dp)
        return remember(radius) { RoundedCornerShape(radius) }
    }

    @Composable
    override fun Badge(
        role: BadgeRole,
        fill: Color,
        modifier: Modifier,
        variant: Int,
        borderColor: Color?,
        content: @Composable BoxScope.() -> Unit,
    ) = NothingBadgeImpl(role, badgeShape(role, variant), fill, modifier, borderColor, content)

    @Composable
    override fun TopBarDecoration(modifier: Modifier) = NothingTopBarRule(modifier)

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
        val tuning = LocalDesign.current.nothingTuning()
        val dark = scheme.isNothingDark()
        val interaction = remember { MutableInteractionSource() }
        val scale = pressScale(interaction, onClick != null, pressedScale = 0.985f)
        val ink = inkOn(fill)
        val dotColor = borderColor ?: ink.copy(alpha = perforationAlpha(role, dark) * tuning.dots)
        val led = role == SurfaceRole.TilePrimary || role == SurfaceRole.Dialog
        val m = modifier
            .graphicsLayer {
                scaleX = scale.value
                scaleY = scale.value
            }
            .clip(shape)
            .background(fill, shape)
            .perforatedOutline(shape, dotColor)
            .then(
                if (led && tuning.red > 0.01f) {
                    Modifier.drawWithContent {
                        drawContent()
                        val inset = 16.dp.toPx()
                        drawLed(Offset(size.width - inset, inset), 2.dp.toPx(), tuning.red, tuning.glyph)
                    }
                } else {
                    Modifier
                },
            )
            .then(
                if (onClick != null) {
                    Modifier.clickable(
                        interactionSource = interaction,
                        indication = LocalIndication.current,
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
private fun NothingBadgeImpl(
    role: BadgeRole,
    shape: Shape,
    fill: Color,
    modifier: Modifier,
    borderColor: Color?,
    content: @Composable BoxScope.() -> Unit,
) {
    val tuning = LocalDesign.current.nothingTuning()
    val ink = inkOn(fill)
    val outline = when (role) {
        BadgeRole.Icon, BadgeRole.Avatar -> borderColor ?: ink.copy(alpha = 0.26f * tuning.dots)
        BadgeRole.Watermark -> borderColor ?: Color.Transparent
        BadgeRole.Hero, BadgeRole.Status -> borderColor ?: Color.Transparent
    }
    val ringed = role == BadgeRole.Hero || role == BadgeRole.Status
    val ringColor = ink.copy(alpha = 0.12f + 0.32f * tuning.dots)
    Box(
        modifier
            .clip(shape)
            .background(fill, shape)
            .perforatedOutline(shape, outline)
            .then(
                if (ringed) {
                    Modifier.drawBehind {
                        val minDim = min(size.width, size.height)
                        val inset = (minDim * 0.09f).coerceAtLeast(3.dp.toPx())
                        val radius = minDim / 2f - inset
                        if (radius > 4.dp.toPx() && ringColor.alpha > 0.01f) {
                            drawDottedCircle(center, radius, ringColor, 1.4.dp.toPx(), 2.8.dp.toPx())
                        }
                        if (role == BadgeRole.Hero && radius > 4.dp.toPx()) {
                            val dot = (minDim * 0.04f).coerceIn(1.6.dp.toPx(), 3.dp.toPx())
                            drawLed(Offset(center.x, center.y - radius), dot, tuning.red, tuning.glyph)
                        }
                    }
                } else {
                    Modifier
                },
            ),
        contentAlignment = Alignment.Center,
        content = content,
    )
}

/** Header rule: dotted hairline, 2-dot brackets at both ends and a static red LED in the centre. */
@Composable
private fun NothingTopBarRule(modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val tuning = LocalDesign.current.nothingTuning()
    val ink = scheme.onSurface
    val hairline = ink.copy(alpha = 0.10f + 0.28f * tuning.dots)
    val bracket = ink.copy(alpha = 0.55f)
    Canvas(modifier.fillMaxWidth().height(5.dp)) {
        val cy = size.height / 2f
        val pitch = 4.dp.toPx()
        val dotR = 0.6.dp.toPx()
        val bracketR = 1.1.dp.toPx()
        val ledR = 1.75.dp.toPx()
        val edge = 6.dp.toPx()
        val gapHalf = 10.dp.toPx()
        if (size.width < edge * 4f + gapHalf * 2f) return@Canvas
        val cx = size.width / 2f
        // Brackets: two bold dots hugging each edge.
        for (x in floatArrayOf(edge, edge + bracketR * 3.2f, size.width - edge, size.width - edge - bracketR * 3.2f)) {
            drawCircle(bracket, bracketR, Offset(x, cy))
        }
        val start = edge + bracketR * 3.2f + pitch * 1.5f
        val end = size.width - start
        var x = start
        while (x <= end) {
            if (abs(x - cx) > gapHalf) drawCircle(hairline, dotR, Offset(x, cy))
            x += pitch
        }
        drawLed(Offset(cx, cy), ledR, tuning.red.coerceAtLeast(0.35f), tuning.glyph * 0.6f)
    }
}

object NothingGlyphControlRenderer : ControlRenderer {
    override val id = NOTHING_GLYPH_ID
    override val label = "Glyph Hardware"
    override val params = NothingParams

    @Composable
    override fun Button(
        onPress: (() -> Unit)?,
        modifier: Modifier,
        kind: ButtonKind,
        size: ButtonSize,
        prefix: ImageVector?,
        content: @Composable RowScope.() -> Unit,
    ) = NothingButtonImpl(onPress, modifier, kind, size, prefix, content)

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
    ) = NothingActionButtonImpl(phase, onPress, modifier, size, idleLabel, busyLabel, doneLabel, icon)

    @Composable
    override fun IconAction(
        onPress: (() -> Unit)?,
        label: String,
        modifier: Modifier,
        kind: IconActionKind,
        content: @Composable () -> Unit,
    ) = NothingIconActionImpl(onPress, label, modifier, kind, content)

    @Composable
    override fun ChoiceChip(
        selected: Boolean,
        onClick: () -> Unit,
        label: String,
        modifier: Modifier,
        icon: ImageVector?,
        enabled: Boolean,
    ) = NothingChoiceChipImpl(selected, onClick, label, modifier, icon, enabled)

    @Composable
    override fun Switch(
        checked: Boolean,
        onCheckedChange: ((Boolean) -> Unit)?,
        modifier: Modifier,
        enabled: Boolean,
    ) = NothingSwitchImpl(checked, onCheckedChange, modifier, enabled)

    @Composable
    override fun Slider(
        value: Float,
        onValueChange: (Float) -> Unit,
        modifier: Modifier,
        valueRange: ClosedFloatingPointRange<Float>,
        enabled: Boolean,
        onValueChangeFinished: (() -> Unit)?,
    ) = NothingSliderImpl(value, onValueChange, modifier, valueRange, enabled, onValueChangeFinished)

    @Composable
    override fun SlideToConfirm(
        label: String,
        confirmedLabel: String,
        confirmed: Boolean,
        onConfirm: () -> Unit,
        modifier: Modifier,
        enabled: Boolean,
    ) = NothingSlideToConfirmImpl(label, confirmedLabel, confirmed, onConfirm, modifier, enabled)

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
    ) = NothingProgressTrackImpl(progress, color, modifier, height, trackColor, haloColor, threshold, marker)

    @Composable
    override fun SegmentedChrome(
        modifier: Modifier,
        content: @Composable BoxScope.() -> Unit,
    ) = NothingSegmentedChromeImpl(modifier, content)

    @Composable
    override fun SegmentedPill(
        modifier: Modifier,
        fill: Color,
        borderColor: Color?,
    ) = NothingSegmentedPillImpl(modifier, fill, borderColor)

    override fun iconOverride(featureId: String): ImageVector? = NothingIcons.forId(featureId)

    @Composable
    override fun ThemedIcon(
        icon: ImageVector,
        contentDescription: String?,
        modifier: Modifier,
        tint: Color,
    ) = NothingThemedIcon(icon, contentDescription, modifier, tint)
}

object NothingDockNavBarRenderer : NavBarRenderer {
    override val id = NOTHING_DOCK_ID
    override val label = "Glyph Capsule"
    override val params = NothingParams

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
        val tuning = LocalDesign.current.nothingTuning()
        val dark = scheme.isNothingDark()
        val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)
        val dockFill = scheme.surfaceContainerLow
        val dotColor = inkOn(dockFill).copy(alpha = (if (dark) 0.36f else 0.30f) * tuning.dots)
        val shadow = AppTheme.tones.shadow
        val indicator = scheme.primary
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
                .then(if (shadow.alpha > 0f) Modifier.dockShadow(shadow) else Modifier)
                .clip(CircleShape)
                .background(dockFill, CircleShape)
                .perforatedOutline(CircleShape, dotColor)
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
                        val travel = abs(pos - pos.roundToInt()) * 2f
                        val speed = (abs(latestVelocity()) * 2.2f).coerceIn(0f, 1f)
                        val stretch = maxOf(travel * 0.10f, speed * 0.12f) + liftNow * 0.04f
                        val pillW = (slotW * (1f + stretch)).coerceAtMost(trackW)
                        val centerX = pad + (pos + 0.5f) * slotW
                        val left = (centerX - pillW / 2f).coerceIn(pad, (size.width - pad - pillW).coerceAtLeast(pad))
                        val top = pad - liftNow * 1.5.dp.toPx()
                        drawRoundRect(
                            color = indicator,
                            topLeft = Offset(left, top),
                            size = Size(pillW, trackH),
                            cornerRadius = CornerRadius(trackH / 2f, trackH / 2f),
                        )
                        // The LED sits under the label inside the pill and dims while the pill is between tabs.
                        val settle = 1f - travel.coerceIn(0f, 1f)
                        drawLed(
                            center = Offset(left + pillW / 2f, top + trackH - 4.dp.toPx()),
                            radius = 2.dp.toPx(),
                            strength = tuning.red.coerceAtLeast(0.3f) * settle,
                            glow = tuning.glyph,
                        )
                    },
            )
            CompositionLocalProvider(LocalNothingIconLed provides false) {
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
