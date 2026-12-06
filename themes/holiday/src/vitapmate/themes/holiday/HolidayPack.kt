package vitapmate.themes.holiday

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Surface as M3Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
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
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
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
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.ButtonKind
import vitapmate.ui.system.ControlRenderer
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.DesignPreset
import vitapmate.ui.system.FONT_SANS
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.MOTION_GENTLE
import vitapmate.ui.system.NavBarRenderer
import vitapmate.ui.system.PreviewKind
import vitapmate.ui.system.SharedNavItem
import vitapmate.ui.system.SurfaceRenderer
import vitapmate.ui.system.SurfaceRole
import vitapmate.ui.system.ThemePack
import vitapmate.ui.system.ThemePalette
import vitapmate.ui.system.ThemeParam
import vitapmate.ui.system.isReducedMotion
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

const val HOLIDAY_PACK_ID = "holiday"
const val HOLIDAY_FROST_SURFACE_ID = "holiday_frost"
const val HOLIDAY_GLOW_CONTROLS_ID = "holiday_glow"
const val HOLIDAY_BAR_NAV_ID = "holiday_bar"
const val HOLIDAY_SNOW_ATMOSPHERE_ID = "holiday_snow"
const val WINTER_GALA_PALETTE_ID = "winter_gala"

const val PARAM_SNOW = "holiday.snow"
const val PARAM_WIND = "holiday.wind"
const val PARAM_SPARKLE = "holiday.sparkle"
const val PARAM_FROST = "holiday.frost"
const val PARAM_GOLD = "holiday.gold"

val ParamSnow = ThemeParam(PARAM_SNOW, "Snow amount", 0.65f, 0f, 1f)
val ParamWind = ThemeParam(PARAM_WIND, "Wind sway", 0.45f, 0f, 1f)
val ParamSparkle = ThemeParam(PARAM_SPARKLE, "New Year sparkle", 0.6f, 0f, 1f)
val ParamFrost = ThemeParam(PARAM_FROST, "Frost edge sheen", 0.65f, 0f, 1f)
val ParamGold = ThemeParam(PARAM_GOLD, "Warm gold rim", 0.75f, 0f, 1f)

private val ChampagneGoldLight = Color(0xFFD4A017)
private val ChampagneGoldBright = Color(0xFFFCD34D)
private val HollyCrimsonLight = Color(0xFFB91C1C)
private val HollyCrimsonDark = Color(0xFFF87171)
private val FrostWhite = Color(0xFFF3FAFF)
private val SnowWarmWhite = Color(0xFFFFFDF8)

/**
 * Seasonal Holiday theme pack celebrating Christmas and New Year: winter evergreen & holly tones,
 * warm champagne-gold rims, frosted snow-cap edges, multi-depth snowfall, and midnight gold sparkles.
 */
object HolidayPack : ThemePack {
    override val id = HOLIDAY_PACK_ID

    override val preset = DesignPreset(
        id = HOLIDAY_PACK_ID,
        label = "Holiday",
        tagline = "Christmas snow, evergreen & New Year gold",
        badge = "Xmas & NY",
        config = DesignConfig(
            presetId = HOLIDAY_PACK_ID,
            surfaceId = HOLIDAY_FROST_SURFACE_ID,
            controlsId = HOLIDAY_GLOW_CONTROLS_ID,
            navBarId = HOLIDAY_BAR_NAV_ID,
            atmosphereId = HOLIDAY_SNOW_ATMOSPHERE_ID,
            paletteId = WINTER_GALA_PALETTE_ID,
            fontId = FONT_SANS,
            motionId = MOTION_GENTLE,
            cornerScale = 1.05f,
            borderScale = 1.1f,
            shadowScale = 1f,
            atmosphereIntensity = 0.72f,
            params = mapOf(
                PARAM_SNOW to 0.65f,
                PARAM_WIND to 0.45f,
                PARAM_SPARKLE to 0.6f,
                PARAM_FROST to 0.65f,
                PARAM_GOLD to 0.75f,
            ),
        ),
        previewPrimary = Color(0xFF14532D),
        previewSurface = Color(0xFFF9F7F2),
        previewAccent = Color(0xFFC81E3A),
        previewKind = PreviewKind.Festive,
    )

    override val surfaces = listOf(HolidayFrostSurfaceRenderer)
    override val controls = listOf(HolidayGlowControlRenderer)
    override val navBars = listOf(HolidayBarNavRenderer)
    override val atmospheres = listOf(HolidayAtmosphere)
    override val palettes = listOf(WinterGalaPalette)
}

val WinterGalaPalette = ThemePalette(
    id = WINTER_GALA_PALETTE_ID,
    label = "Winter & Gold",
    primarySwatch = Color(0xFF165B33),
    accentSwatch = Color(0xFFD4A017),
    surfaceSwatch = Color(0xFFFAF8F3),
    resolve = ::winterGalaColorScheme,
)

private fun winterGalaColorScheme(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val scheme = if (!dark) {
        lightColorScheme(
            primary = Color(0xFF165B33),
            onPrimary = Color(0xFFFFFFFF),
            primaryContainer = Color(0xFFD5EFE0),
            onPrimaryContainer = Color(0xFF0A2E19),
            inversePrimary = Color(0xFF6EE7B7),
            secondary = Color(0xFF916A0B),
            onSecondary = Color(0xFFFFFFFF),
            secondaryContainer = Color(0xFFF7E9C4),
            onSecondaryContainer = Color(0xFF332300),
            tertiary = HollyCrimsonLight,
            onTertiary = Color(0xFFFFFFFF),
            tertiaryContainer = Color(0xFFFEE2E2),
            onTertiaryContainer = Color(0xFF450A0A),
            background = Color(0xFFF3EDE2),
            onBackground = Color(0xFF16211A),
            surface = Color(0xFFF3EDE2),
            onSurface = Color(0xFF16211A),
            surfaceVariant = Color(0xFFE4DDD0),
            onSurfaceVariant = Color(0xFF46564B),
            surfaceTint = Color(0xFF165B33),
            inverseSurface = Color(0xFF212E26),
            inverseOnSurface = Color(0xFFF3F1EA),
            error = Color(0xFFB91C1C),
            onError = Color(0xFFFFFFFF),
            errorContainer = Color(0xFFFEE2E2),
            onErrorContainer = Color(0xFF450A0A),
            outline = Color(0xFF728076),
            outlineVariant = Color(0xFFCCC3B3),
            scrim = Color.Black,
            surfaceBright = Color(0xFFFFFDF9),
            surfaceDim = Color(0xFFE4DDD0),
            surfaceContainerLowest = Color(0xFFFFFDF9),
            surfaceContainerLow = Color(0xFFF6F1E7),
            surfaceContainer = Color(0xFFEDE6D9),
            surfaceContainerHigh = Color(0xFFE6DEC9),
            surfaceContainerHighest = Color(0xFFDDD4BE),
        )
    } else {
        val bg = if (pureBlack) Color.Black else Color(0xFF0C1612)
        val lowest = if (pureBlack) Color.Black else Color(0xFF08100D)
        val low = if (pureBlack) Color(0xFF101B16) else Color(0xFF121F1A)
        val mid = if (pureBlack) Color(0xFF15241D) else Color(0xFF172721)
        val high = if (pureBlack) Color(0xFF1C2E26) else Color(0xFF1E322A)
        val highest = if (pureBlack) Color(0xFF243A30) else Color(0xFF263E35)
        darkColorScheme(
            primary = Color(0xFF5CE1A6),
            onPrimary = Color(0xFF042416),
            primaryContainer = Color(0xFF13442D),
            onPrimaryContainer = Color(0xFFD1FAE5),
            inversePrimary = Color(0xFF165B33),
            secondary = ChampagneGoldBright,
            onSecondary = Color(0xFF332300),
            secondaryContainer = Color(0xFF1D342A),
            onSecondaryContainer = Color(0xFFFDE68A),
            tertiary = HollyCrimsonDark,
            onTertiary = Color(0xFF450A0A),
            tertiaryContainer = Color(0xFF661A1E),
            onTertiaryContainer = Color(0xFFFEE2E2),
            background = bg,
            onBackground = Color(0xFFEBF2EE),
            surface = bg,
            onSurface = Color(0xFFEBF2EE),
            surfaceVariant = Color(0xFF22352D),
            onSurfaceVariant = Color(0xFFA7BDB1),
            surfaceTint = Color(0xFF6EE7B7),
            inverseSurface = Color(0xFFEBF2EE),
            inverseOnSurface = Color(0xFF14211B),
            error = Color(0xFFFFB4AB),
            onError = Color(0xFF690005),
            errorContainer = Color(0xFF93000A),
            onErrorContainer = Color(0xFFFFDAD6),
            outline = Color(0xFF6E8A7C),
            outlineVariant = Color(0xFF2B4238),
            scrim = Color.Black,
            surfaceBright = Color(0xFF2B443A),
            surfaceDim = bg,
            surfaceContainerLowest = lowest,
            surfaceContainerLow = low,
            surfaceContainer = mid,
            surfaceContainerHigh = high,
            surfaceContainerHighest = highest,
        )
    }

    val accentTone = if (!dark) {
        Tone(
            base = scheme.primary,
            subtle = Color(0xFFE4F4EB),
            onSubtle = scheme.onPrimaryContainer,
        )
    } else {
        Tone(
            base = scheme.primary,
            subtle = Color(0xFF153A2A),
            onSubtle = scheme.onPrimaryContainer,
        )
    }
    return scheme to AppPalette.fromSeed(scheme, dark, accentTone, Color(0xFF165B33))
}

private fun goldAccentColor(dark: Boolean): Color = if (dark) ChampagneGoldBright else ChampagneGoldLight

private fun hollyAccentColor(dark: Boolean): Color = if (dark) HollyCrimsonDark else HollyCrimsonLight

/**
 * Soft, plump, scalloped winter snowflake/star silhouette built with smooth cubic curves
 * between gentle outer lobes and inner valleys so centered badges (`100%`, icons) fit cleanly.
 */
@Immutable
data class FestiveStarShape(
    val points: Int = 8,
    val innerRatio: Float = 0.80f,
) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val path = buildFestiveStarPath(size, points.coerceAtLeast(3), innerRatio.coerceIn(0.45f, 0.96f))
        return Outline.Generic(path)
    }
}

/**
 * Smooth festive bauble silhouette paired with a warm champagne-gold ornament ring
 * and subtle snowy top specular arc drawn inside [HolidayFrostSurfaceRenderer.Badge].
 */
val FestiveOrnamentShape: Shape = CircleShape

private val DefaultFestiveStarShape = FestiveStarShape()

private fun buildFestiveStarPath(size: Size, points: Int, innerRatio: Float): Path {
    val path = Path()
    val w = size.width
    val h = size.height
    if (w <= 0f || h <= 0f) return path

    val cx = w * 0.5f
    val cy = h * 0.5f
    val rx = cx
    val ry = cy
    val totalVertices = points * 2
    val step = (PI / points).toFloat()
    val startAngle = (-PI * 0.5).toFloat()
    val outerHandle = step * 0.42f
    val innerHandle = step * 0.38f

    fun radiusScale(index: Int): Float = if (index % 2 == 0) 1f else innerRatio
    fun handleScale(index: Int): Float = if (index % 2 == 0) outerHandle else innerHandle

    path.moveTo(cx + rx * cos(startAngle), cy + ry * sin(startAngle))

    for (i in 0 until totalVertices) {
        val next = (i + 1) % totalVertices
        val a0 = startAngle + i * step
        val a1 = startAngle + (i + 1) * step

        val r0 = radiusScale(i)
        val r1 = radiusScale(next)
        val c0 = cos(a0)
        val s0 = sin(a0)
        val c1 = cos(a1)
        val s1 = sin(a1)

        val x0 = cx + rx * r0 * c0
        val y0 = cy + ry * r0 * s0
        val x1 = cx + rx * r1 * c1
        val y1 = cy + ry * r1 * s1

        val h0 = r0 * handleScale(i)
        val h1 = r1 * handleScale(next)

        // Tangent to ellipse at angle a in increasing-angle direction is (-rx * sin(a), ry * cos(a)).
        path.cubicTo(
            x0 - rx * h0 * s0,
            y0 + ry * h0 * c0,
            x1 + rx * h1 * s1,
            y1 - ry * h1 * c1,
            x1,
            y1,
        )
    }
    path.close()
    return path
}

object HolidayFrostSurfaceRenderer : SurfaceRenderer {
    override val id = HOLIDAY_FROST_SURFACE_ID
    override val label = "Holiday Frost"
    override val params = listOf(ParamFrost, ParamGold)

    @Composable
    override fun containerShape(role: SurfaceRole, fallback: Shape): Shape {
        val shapes = LocalDesign.current.shapes
        return when (role) {
            SurfaceRole.Card, SurfaceRole.Dialog -> RoundedCornerShape(shapes.cornerRadius(24.dp))
            SurfaceRole.Tile, SurfaceRole.TilePrimary, SurfaceRole.Panel -> RoundedCornerShape(shapes.cornerRadius(20.dp))
            SurfaceRole.Chip -> CircleShape
            else -> fallback
        }
    }

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape = when (role) {
        BadgeRole.Hero, BadgeRole.Status, BadgeRole.Watermark -> DefaultFestiveStarShape
        BadgeRole.Icon, BadgeRole.Avatar -> FestiveOrnamentShape
    }

    @Composable
    override fun Badge(
        role: BadgeRole,
        fill: Color,
        modifier: Modifier,
        variant: Int,
        borderColor: Color?,
        content: @Composable BoxScope.() -> Unit,
    ) = FestiveBadgeImpl(role, fill, modifier, variant, borderColor, content)

    @Composable
    override fun TopBarDecoration(modifier: Modifier) = FestiveGarlandImpl(modifier)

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
        val dark = scheme.surface.luminance() < 0.5f
        val frost = design.param(PARAM_FROST, 0.65f)
        val gold = design.param(PARAM_GOLD, 0.75f)
        val borderScale = design.config.borderScale

        val warmTint = if (dark) Color(0xFF14241D) else Color(0xFFFFFDF8)
        val surfaceFill = when (role) {
            SurfaceRole.TilePrimary -> fill
            SurfaceRole.Dialog, SurfaceRole.Sheet, SurfaceRole.Toast -> lerp(fill, warmTint, if (dark) 0.14f else 0.25f)
            SurfaceRole.TopBar, SurfaceRole.Input -> lerp(fill, warmTint, 0.08f)
            else -> lerp(fill, warmTint, if (dark) 0.12f else 0.18f)
        }

        val roleFrostFactor = when (role) {
            SurfaceRole.Card, SurfaceRole.Panel, SurfaceRole.Dialog, SurfaceRole.Sheet -> 1f
            SurfaceRole.Tile, SurfaceRole.TilePrimary, SurfaceRole.Toast -> 0.78f
            SurfaceRole.Chip -> 0.55f
            SurfaceRole.TopBar, SurfaceRole.Input -> 0.35f
        }
        val frostStrength = (frost * roleFrostFactor).coerceIn(0f, 1f)

        val baseBorder = borderColor ?: when (role) {
            SurfaceRole.TilePrimary -> scheme.primary.copy(alpha = 0.45f)
            SurfaceRole.Panel -> scheme.outlineVariant.copy(alpha = if (dark) 0.52f else 0.65f)
            else -> scheme.outlineVariant.copy(alpha = if (dark) 0.62f else 0.78f)
        }
        val goldColor = goldAccentColor(dark)
        val goldFactor = when (role) {
            SurfaceRole.Card, SurfaceRole.Dialog, SurfaceRole.Sheet, SurfaceRole.Toast -> gold
            SurfaceRole.Tile, SurfaceRole.TilePrimary, SurfaceRole.Panel -> gold * 0.8f
            SurfaceRole.Chip -> gold * 0.72f
            SurfaceRole.TopBar, SurfaceRole.Input -> gold * 0.42f
        }.coerceIn(0f, 1f)

        val borderWidth = if (borderScale <= 0.02f) {
            0.dp
        } else {
            val baseDp = if (borderColor != null || role == SurfaceRole.Dialog || role == SurfaceRole.Toast) 1.15f else 0.9f
            (baseDp * borderScale).coerceIn(0.5f, 2.4f).dp
        }

        val borderBrush = Brush.linearGradient(
            colors = listOf(
                lerp(baseBorder, goldColor.copy(alpha = if (dark) 0.56f else 0.62f), goldFactor * 0.85f),
                lerp(baseBorder, scheme.primary.copy(alpha = if (dark) 0.34f else 0.32f), 0.35f),
                lerp(baseBorder, goldColor.copy(alpha = if (dark) 0.42f else 0.48f), goldFactor * 0.65f),
            ),
        )

        val frostHighlight = if (dark) FrostWhite else Color.White
        val frostEdgeCool = if (dark) Color(0xFFBFE6FF) else Color(0xFFD9EEFA)

        val m = modifier
            .clip(shape)
            .background(surfaceFill, shape)
            .drawWithContent {
                drawContent()
                if (frostStrength > 0.02f && size.height > 0f) {
                    // Soft snow-cap frost sheen kept shallow at the top rim so text contrast stays crisp.
                    val capHeight = (size.height * 0.22f).coerceIn(10.dp.toPx(), 34.dp.toPx())
                    val topAlpha = (if (dark) 0.13f else 0.42f) * frostStrength
                    drawRect(
                        brush = Brush.verticalGradient(
                            colors = listOf(
                                frostHighlight.copy(alpha = topAlpha),
                                frostEdgeCool.copy(alpha = topAlpha * 0.28f),
                                Color.Transparent,
                            ),
                            startY = 0f,
                            endY = capHeight,
                        ),
                        topLeft = Offset.Zero,
                        size = Size(size.width, capHeight),
                    )
                    drawLine(
                        brush = Brush.horizontalGradient(
                            colors = listOf(
                                Color.Transparent,
                                frostHighlight.copy(alpha = (if (dark) 0.28f else 0.72f) * frostStrength),
                                goldColor.copy(alpha = (if (dark) 0.22f else 0.34f) * goldFactor),
                                frostHighlight.copy(alpha = (if (dark) 0.24f else 0.65f) * frostStrength),
                                Color.Transparent,
                            ),
                        ),
                        start = Offset(0f, 0.75.dp.toPx()),
                        end = Offset(size.width, 0.75.dp.toPx()),
                        strokeWidth = 1.25.dp.toPx(),
                    )
                }
            }
            .then(if (borderWidth > 0.dp) Modifier.border(borderWidth, borderBrush, shape) else Modifier)
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(padding)

        Box(m, content = content)
    }
}

@Composable
private fun FestiveBadgeImpl(
    role: BadgeRole,
    fill: Color,
    modifier: Modifier,
    variant: Int,
    borderColor: Color?,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.surface.luminance() < 0.5f
    val gold = design.param(PARAM_GOLD, 0.75f)
    val frost = design.param(PARAM_FROST, 0.65f)
    val borderScale = design.config.borderScale
    val goldColor = goldAccentColor(dark)
    val shape = HolidayFrostSurfaceRenderer.badgeShape(role, variant)
    val isOrnament = role == BadgeRole.Icon || role == BadgeRole.Avatar

    val borderWidth = if (borderScale <= 0.02f && borderColor == null) {
        0.dp
    } else {
        val baseDp = when {
            borderColor != null -> 1.35f
            role == BadgeRole.Hero -> 1.4f
            isOrnament -> 1.3f
            else -> 1.2f
        }
        (baseDp * borderScale.coerceAtLeast(0.5f)).coerceIn(0.6f, 2.4f).dp
    }

    val goldAlpha = (if (dark) 0.74f else 0.82f) * (0.35f + 0.65f * gold)
    val topRim = lerp(FrostWhite, ChampagneGoldBright, 0.68f).copy(alpha = goldAlpha)
    val midRim = borderColor?.let { lerp(it, goldColor, 0.45f * gold) }
        ?: goldColor.copy(alpha = (if (dark) 0.60f else 0.70f) * (0.32f + 0.68f * gold))
    val bottomRim = lerp(midRim, goldColor, 0.5f * gold).copy(alpha = (if (dark) 0.52f else 0.60f) * (0.32f + 0.68f * gold))
    val rimBrush = Brush.linearGradient(colors = listOf(topRim, midRim, bottomRim))

    Box(
        modifier = modifier
            .clip(shape)
            .background(fill, shape)
            .drawBehind {
                if (size.minDimension <= 0f) return@drawBehind
                if (!isOrnament && frost > 0.04f) {
                    // Subtle snowy top-edge frost glaze behind star badge content so text stays crisp.
                    drawRect(
                        brush = Brush.verticalGradient(
                            colors = listOf(
                                FrostWhite.copy(alpha = (if (dark) 0.22f else 0.44f) * frost),
                                Color.Transparent,
                            ),
                            startY = 0f,
                            endY = size.height * 0.44f,
                        ),
                    )
                }
                if (gold > 0.05f && role != BadgeRole.Avatar) {
                    drawRect(
                        brush = Brush.verticalGradient(
                            colors = listOf(
                                Color.Transparent,
                                goldColor.copy(alpha = (if (dark) 0.14f else 0.12f) * gold),
                            ),
                            startY = size.height * 0.58f,
                            endY = size.height,
                        ),
                    )
                }
            }
            .drawWithContent {
                drawContent()
                if (isOrnament && frost > 0.04f && size.minDimension > 0f) {
                    // Glossy snow-cap specular arc inside festive bauble ornaments.
                    val inset = (size.minDimension * 0.14f).coerceAtLeast(3.dp.toPx())
                    val arcW = (size.width - inset * 2f).coerceAtLeast(0f)
                    val arcH = (size.height - inset * 2f).coerceAtLeast(0f)
                    if (arcW > 0f && arcH > 0f) {
                        val specularAlpha = (if (dark) 0.38f else 0.68f) * frost * if (role == BadgeRole.Avatar) 0.72f else 1f
                        drawArc(
                            brush = Brush.horizontalGradient(
                                colors = listOf(
                                    Color.Transparent,
                                    FrostWhite.copy(alpha = specularAlpha),
                                    Color.White.copy(alpha = specularAlpha),
                                    Color.Transparent,
                                ),
                                startX = inset,
                                endX = size.width - inset,
                            ),
                            startAngle = -132f,
                            sweepAngle = 84f,
                            useCenter = false,
                            topLeft = Offset(inset, inset),
                            size = Size(arcW, arcH),
                            style = Stroke(
                                width = (size.minDimension * 0.055f).coerceIn(1.2.dp.toPx(), 2.4.dp.toPx()),
                                cap = StrokeCap.Round,
                            ),
                        )
                    }
                }
            }
            .then(if (borderWidth > 0.dp) Modifier.border(borderWidth, rimBrush, shape) else Modifier),
        contentAlignment = Alignment.Center,
        content = content,
    )
}

object HolidayGlowControlRenderer : ControlRenderer {
    override val id = HOLIDAY_GLOW_CONTROLS_ID
    override val label = "Holiday Glow"
    override val params = listOf(ParamGold, ParamFrost)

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
        val dark = scheme.surface.luminance() < 0.5f
        val gold = design.param(PARAM_GOLD, 0.75f)
        val frost = design.param(PARAM_FROST, 0.65f)
        val shape = design.shapes.pill
        val enabled = onPress != null
        val goldColor = goldAccentColor(dark)
        val hollyColor = hollyAccentColor(dark)

        val fillColor = when (kind) {
            ButtonKind.Primary -> scheme.primary
            ButtonKind.Tonal -> lerp(scheme.primaryContainer, if (dark) Color(0xFF1A3A2C) else Color(0xFFEDF7F2), 0.3f)
            ButtonKind.Outline -> if (dark) scheme.surfaceContainerLow.copy(alpha = 0.65f) else SnowWarmWhite.copy(alpha = 0.85f)
            ButtonKind.Ghost -> Color.Transparent
            ButtonKind.Danger -> if (dark) scheme.error else hollyColor
        }
        val contentColor = when (kind) {
            ButtonKind.Primary -> scheme.onPrimary
            ButtonKind.Tonal -> scheme.onPrimaryContainer
            ButtonKind.Outline -> scheme.primary
            ButtonKind.Ghost -> scheme.primary
            ButtonKind.Danger -> if (dark) scheme.onError else Color.White
        }

        val borderWidth = if (kind == ButtonKind.Ghost || design.config.borderScale <= 0.02f) {
            0.dp
        } else {
            val base = when (kind) {
                ButtonKind.Primary, ButtonKind.Danger -> 1.25f
                ButtonKind.Outline -> 1.15f
                ButtonKind.Tonal -> 1.0f
                ButtonKind.Ghost -> 0f
            }
            (base * design.config.borderScale).coerceIn(0.6f, 2.4f).dp
        }

        val borderBrush = when (kind) {
            ButtonKind.Primary, ButtonKind.Danger -> Brush.verticalGradient(
                colors = listOf(
                    lerp(Color.White.copy(alpha = 0.45f), ChampagneGoldBright, gold).copy(alpha = 0.72f * (0.4f + 0.6f * gold)),
                    goldColor.copy(alpha = 0.42f * (0.35f + 0.65f * gold)),
                ),
            )
            ButtonKind.Tonal, ButtonKind.Outline -> Brush.linearGradient(
                colors = listOf(
                    scheme.primary.copy(alpha = if (dark) 0.45f else 0.38f),
                    FrostWhite.copy(alpha = (if (dark) 0.26f else 0.75f) * frost),
                    goldColor.copy(alpha = 0.48f * gold),
                ),
            )
            ButtonKind.Ghost -> Brush.linearGradient(listOf(Color.Transparent, Color.Transparent))
        }

        val showSheen = (kind == ButtonKind.Primary || kind == ButtonKind.Danger || kind == ButtonKind.Tonal) && frost > 0.05f

        Box(
            modifier = modifier
                .defaultMinSize(minHeight = size.min)
                .alpha(if (enabled) 1f else 0.42f)
                .clip(shape)
                .background(fillColor, shape)
                .drawBehind {
                    if (showSheen) {
                        val sheenAlpha = when (kind) {
                            ButtonKind.Primary, ButtonKind.Danger -> if (dark) 0.14f else 0.22f
                            else -> if (dark) 0.10f else 0.34f
                        } * frost
                        drawRect(
                            brush = Brush.verticalGradient(
                                colors = listOf(
                                    Color.White.copy(alpha = sheenAlpha),
                                    Color.Transparent,
                                ),
                                startY = 0f,
                                endY = this.size.height * 0.55f,
                            ),
                        )
                    }
                }
                .then(if (borderWidth > 0.dp) Modifier.border(borderWidth, borderBrush, shape) else Modifier)
                .clickable(enabled = enabled, role = Role.Button, onClick = { onPress?.invoke() })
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
        val dark = scheme.surface.luminance() < 0.5f
        val gold = design.param(PARAM_GOLD, 0.75f)
        val reduced = isReducedMotion()
        val shape = design.shapes.pill
        val goldColor = goldAccentColor(dark)

        val label = when (phase) {
            ActionPhase.Idle -> idleLabel
            ActionPhase.Busy -> busyLabel
            ActionPhase.Done -> doneLabel
        }
        val enabled = phase == ActionPhase.Idle && onPress != null

        val targetFill = when (phase) {
            ActionPhase.Idle -> scheme.primary
            ActionPhase.Busy -> lerp(scheme.primary, goldColor, if (dark) 0.16f else 0.14f)
            ActionPhase.Done -> tones.success.base
        }
        val targetContent = when (phase) {
            ActionPhase.Done -> if (dark) scheme.surface else Color.White
            else -> scheme.onPrimary
        }
        val fill by animateColorAsState(targetFill, label = "holiday.action.fill")
        val contentColor by animateColorAsState(targetContent, label = "holiday.action.content")

        val sheenPos = if (phase == ActionPhase.Busy && !reduced) {
            val transition = rememberInfiniteTransition(label = "holiday.action.sheen")
            val t by transition.animateFloat(
                initialValue = -0.35f,
                targetValue = 1.35f,
                animationSpec = infiniteRepeatable(tween(1500, easing = LinearEasing), RepeatMode.Restart),
                label = "holiday.action.sheen.pos",
            )
            t
        } else {
            -1f
        }

        val borderWidth = if (design.config.borderScale <= 0.02f) {
            0.dp
        } else {
            (1.3f * design.config.borderScale).coerceIn(0.6f, 2.4f).dp
        }
        val rimBrush = Brush.linearGradient(
            colors = listOf(
                ChampagneGoldBright.copy(alpha = (if (phase == ActionPhase.Done) 0.9f else 0.72f) * (0.35f + 0.65f * gold)),
                goldColor.copy(alpha = 0.55f * (0.35f + 0.65f * gold)),
            ),
        )

        Box(
            modifier = modifier
                .defaultMinSize(minHeight = size.min)
                .alpha(if (phase == ActionPhase.Idle && onPress == null) 0.42f else 1f)
                .clip(shape)
                .background(fill, shape)
                .drawBehind {
                    drawRect(
                        brush = Brush.verticalGradient(
                            colors = listOf(
                                ChampagneGoldBright.copy(alpha = (if (dark) 0.14f else 0.22f) * gold),
                                Color.Transparent,
                            ),
                            startY = 0f,
                            endY = this.size.height * 0.55f,
                        ),
                    )
                    if (sheenPos >= -0.35f && this.size.width > 0f) {
                        val cx = sheenPos * this.size.width
                        val band = this.size.width * 0.28f
                        drawRect(
                            brush = Brush.horizontalGradient(
                                colors = listOf(
                                    Color.Transparent,
                                    ChampagneGoldBright.copy(alpha = 0.34f * (0.4f + 0.6f * gold)),
                                    Color.Transparent,
                                ),
                                startX = cx - band,
                                endX = cx + band,
                            ),
                        )
                    }
                }
                .then(if (borderWidth > 0.dp) Modifier.border(borderWidth, rimBrush, shape) else Modifier)
                .clickable(enabled = enabled, role = Role.Button, onClick = { onPress?.invoke() })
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
    override fun IconAction(
        onPress: (() -> Unit)?,
        label: String,
        modifier: Modifier,
        kind: IconActionKind,
        content: @Composable () -> Unit,
    ) {
        val scheme = MaterialTheme.colorScheme
        val design = LocalDesign.current
        val dark = scheme.surface.luminance() < 0.5f
        val gold = design.param(PARAM_GOLD, 0.75f)
        val frost = design.param(PARAM_FROST, 0.65f)
        val shape = design.shapes.pill
        val enabled = onPress != null
        val goldColor = goldAccentColor(dark)

        val bgColor = when (kind) {
            IconActionKind.Plain -> Color.Transparent
            IconActionKind.Tonal -> scheme.primaryContainer.copy(alpha = if (dark) 0.72f else 0.85f)
            IconActionKind.Outline -> if (dark) scheme.surfaceContainerLow.copy(alpha = 0.65f) else SnowWarmWhite.copy(alpha = 0.85f)
            IconActionKind.Filled -> scheme.primary
        }
        val iconTint = when (kind) {
            IconActionKind.Plain -> scheme.onSurfaceVariant
            IconActionKind.Tonal -> scheme.onPrimaryContainer
            IconActionKind.Outline -> scheme.primary
            IconActionKind.Filled -> scheme.onPrimary
        }

        val borderWidth = if (kind == IconActionKind.Plain || design.config.borderScale <= 0.02f) {
            0.dp
        } else {
            (1.05f * design.config.borderScale).coerceIn(0.55f, 2.2f).dp
        }
        val rimBrush = Brush.linearGradient(
            colors = listOf(
                goldColor.copy(alpha = (if (kind == IconActionKind.Filled) 0.72f else 0.52f) * (0.35f + 0.65f * gold)),
                FrostWhite.copy(alpha = (if (dark) 0.25f else 0.7f) * frost),
            ),
        )

        Box(
            modifier = modifier
                .size(44.dp)
                .alpha(if (enabled) 1f else 0.42f)
                .clip(shape)
                .background(bgColor, shape)
                .then(if (borderWidth > 0.dp) Modifier.border(borderWidth, rimBrush, shape) else Modifier)
                .clickable(enabled = enabled, role = Role.Button, onClick = { onPress?.invoke() })
                .semantics { contentDescription = label },
            contentAlignment = Alignment.Center,
        ) {
            CompositionLocalProvider(LocalContentColor provides iconTint) {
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
        val dark = scheme.surface.luminance() < 0.5f
        val gold = design.param(PARAM_GOLD, 0.75f)
        val frost = design.param(PARAM_FROST, 0.65f)
        val shape = design.shapes.chip
        val goldColor = goldAccentColor(dark)
        val hollyColor = hollyAccentColor(dark)

        val bg by animateColorAsState(
            targetValue = if (selected) {
                scheme.primaryContainer
            } else {
                if (dark) scheme.surfaceContainerLow else SnowWarmWhite
            },
            label = "holiday.chip.bg",
        )
        val fg by animateColorAsState(
            targetValue = if (selected) scheme.onPrimaryContainer else scheme.onSurfaceVariant,
            label = "holiday.chip.fg",
        )
        val borderWidth = if (design.config.borderScale <= 0.02f) {
            0.dp
        } else {
            val base = if (selected) 1.35f else 0.9f
            (base * design.config.borderScale).coerceIn(0.55f, 2.2f).dp
        }
        val borderBrush = if (selected) {
            Brush.linearGradient(
                colors = listOf(
                    goldColor.copy(alpha = 0.85f * (0.4f + 0.6f * gold)),
                    hollyColor.copy(alpha = if (dark) 0.68f else 0.58f),
                    goldColor.copy(alpha = 0.75f * (0.4f + 0.6f * gold)),
                ),
            )
        } else {
            Brush.linearGradient(
                colors = listOf(
                    scheme.outlineVariant.copy(alpha = 0.75f),
                    FrostWhite.copy(alpha = (if (dark) 0.16f else 0.65f) * frost),
                ),
            )
        }

        Box(
            modifier = modifier
                .defaultMinSize(minHeight = 36.dp)
                .alpha(if (enabled) 1f else 0.45f)
                .clip(shape)
                .background(bg, shape)
                .then(if (borderWidth > 0.dp) Modifier.border(borderWidth, borderBrush, shape) else Modifier)
                .clickable(enabled = enabled, role = Role.Checkbox, onClick = onClick)
                .semantics { this.selected = selected }
                .padding(horizontal = 12.dp, vertical = 7.dp),
            contentAlignment = Alignment.Center,
        ) {
            CompositionLocalProvider(LocalContentColor provides fg) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (icon != null) {
                        Icon(
                            icon,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                            tint = if (selected) hollyColor else fg,
                        )
                    } else if (selected) {
                        Box(
                            Modifier
                                .size(6.dp)
                                .clip(CircleShape)
                                .background(hollyColor),
                        )
                    }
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
    ) = FestiveSwitchImpl(checked, onCheckedChange, modifier, enabled)

    @Composable
    override fun Slider(
        value: Float,
        onValueChange: (Float) -> Unit,
        modifier: Modifier,
        valueRange: ClosedFloatingPointRange<Float>,
        enabled: Boolean,
        onValueChangeFinished: (() -> Unit)?,
    ) = FestiveSliderImpl(value, onValueChange, modifier, valueRange, enabled, onValueChangeFinished)

    @Composable
    override fun SlideToConfirm(
        label: String,
        confirmedLabel: String,
        confirmed: Boolean,
        onConfirm: () -> Unit,
        modifier: Modifier,
        enabled: Boolean,
    ) = FestiveSlideToConfirmImpl(label, confirmedLabel, confirmed, onConfirm, modifier, enabled)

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
    ) = FestiveProgressTrackImpl(progress, color, modifier, height, trackColor, haloColor, threshold, marker)

    @Composable
    override fun SegmentedChrome(
        modifier: Modifier,
        content: @Composable BoxScope.() -> Unit,
    ) = FestiveSegmentedChromeImpl(modifier, content)

    @Composable
    override fun SegmentedPill(
        modifier: Modifier,
        fill: Color,
        borderColor: Color?,
    ) = FestiveSegmentedPillImpl(modifier, fill, borderColor)

    override fun iconOverride(featureId: String): ImageVector? = holidayIcon(featureId)

    @Composable
    override fun ThemedIcon(
        icon: ImageVector,
        contentDescription: String?,
        modifier: Modifier,
        tint: Color,
    ) = FestiveHaloIconImpl(icon, contentDescription, modifier, tint)
}

/** Lucide-weight icon over a soft champagne halo that fades out entirely as `holiday.gold` drops to 0. */
@Composable
private fun FestiveHaloIconImpl(
    icon: ImageVector,
    contentDescription: String?,
    modifier: Modifier,
    tint: Color,
) {
    val dark = MaterialTheme.colorScheme.surface.luminance() < 0.5f
    val gold = LocalDesign.current.param(PARAM_GOLD, 0.75f)
    // Bright gold reads as warm light on spruce night; the deeper gold keeps contrast on snow cream.
    val haloColor = if (dark) ChampagneGoldBright else lerp(ChampagneGoldLight, ChampagneGoldBright, 0.4f)
    val haloAlpha = (if (dark) 0.22f else 0.16f) * gold
    Icon(
        icon,
        contentDescription,
        modifier.drawBehind {
            if (haloAlpha <= 0.01f || size.minDimension <= 0f) return@drawBehind
            val radius = size.minDimension * 0.64f
            drawCircle(
                brush = Brush.radialGradient(
                    colors = listOf(
                        haloColor.copy(alpha = haloAlpha),
                        haloColor.copy(alpha = haloAlpha * 0.38f),
                        Color.Transparent,
                    ),
                    center = center,
                    radius = radius,
                ),
                radius = radius,
                center = center,
            )
        },
        tint = tint,
    )
}

/**
 * Top-bar garland: a champagne hairline fading in from both edges toward a centred New Year
 * sparkle, flanked by a holly berry and an evergreen bead on each side. Static (it is always on screen).
 */
@Composable
private fun FestiveGarlandImpl(modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    val gold = LocalDesign.current.param(PARAM_GOLD, 0.75f)
    val goldColor = goldAccentColor(dark)
    val holly = hollyAccentColor(dark)
    val evergreen = scheme.primary
    val starPath = remember { Path() }

    Canvas(modifier.fillMaxWidth().height(6.dp)) {
        if (size.width <= 0f) return@Canvas
        val strength = 0.35f + 0.65f * gold
        val cx = size.width / 2f
        val cy = size.height / 2f
        val inset = 20.dp.toPx()
        val gap = 19.dp.toPx()
        val lineColor = goldColor.copy(alpha = (if (dark) 0.5f else 0.58f) * strength)

        if (cx - gap > inset) {
            val hair = 0.8.dp.toPx()
            drawLine(
                brush = Brush.horizontalGradient(listOf(Color.Transparent, lineColor), startX = inset, endX = cx - gap),
                start = Offset(inset, cy),
                end = Offset(cx - gap, cy),
                strokeWidth = hair,
                cap = StrokeCap.Round,
            )
            drawLine(
                brush = Brush.horizontalGradient(listOf(lineColor, Color.Transparent), startX = cx + gap, endX = size.width - inset),
                start = Offset(cx + gap, cy),
                end = Offset(size.width - inset, cy),
                strokeWidth = hair,
                cap = StrokeCap.Round,
            )
        }

        for (side in listOf(-1f, 1f)) {
            drawCircle(holly.copy(alpha = if (dark) 0.82f else 0.78f), 1.3.dp.toPx(), Offset(cx + side * 9.dp.toPx(), cy))
            drawCircle(evergreen.copy(alpha = if (dark) 0.78f else 0.72f), 1.05.dp.toPx(), Offset(cx + side * 14.dp.toPx(), cy))
        }

        val arm = size.height / 2f
        val waist = arm * 0.2f
        drawCircle(goldColor.copy(alpha = (if (dark) 0.2f else 0.14f) * gold), arm * 1.25f, Offset(cx, cy))
        starPath.reset()
        starPath.moveTo(cx, cy - arm)
        starPath.cubicTo(cx + waist * 0.4f, cy - waist, cx + waist, cy - waist * 0.4f, cx + arm, cy)
        starPath.cubicTo(cx + waist, cy + waist * 0.4f, cx + waist * 0.4f, cy + waist, cx, cy + arm)
        starPath.cubicTo(cx - waist * 0.4f, cy + waist, cx - waist, cy + waist * 0.4f, cx - arm, cy)
        starPath.cubicTo(cx - waist, cy - waist * 0.4f, cx - waist * 0.4f, cy - waist, cx, cy - arm)
        starPath.close()
        drawPath(starPath, goldColor.copy(alpha = 0.95f * strength))
        drawCircle(SnowWarmWhite.copy(alpha = 0.9f * strength), 0.6.dp.toPx(), Offset(cx, cy))
    }
}

@Composable
private fun FestiveSwitchImpl(
    checked: Boolean,
    onCheckedChange: ((Boolean) -> Unit)?,
    modifier: Modifier,
    enabled: Boolean,
) {
        val scheme = MaterialTheme.colorScheme
        val design = LocalDesign.current
        val dark = scheme.surface.luminance() < 0.5f
        val gold = design.param(PARAM_GOLD, 0.75f)
        val goldColor = goldAccentColor(dark)
        val hollyColor = hollyAccentColor(dark)

        val thumbProgress by animateFloatAsState(
            targetValue = if (checked) 1f else 0f,
            animationSpec = spring(dampingRatio = 0.8f, stiffness = 620f),
            label = "holiday.switch.pos",
        )
        val trackStart by animateColorAsState(
            targetValue = if (checked) scheme.primary else scheme.surfaceContainerHighest,
            label = "holiday.switch.trackStart",
        )
        val trackEnd by animateColorAsState(
            targetValue = if (checked) {
                lerp(scheme.primary, hollyColor, if (dark) 0.22f else 0.18f)
            } else {
                scheme.surfaceContainerHigh
            },
            label = "holiday.switch.trackEnd",
        )
        val trackBorder by animateColorAsState(
            targetValue = if (checked) {
                goldColor.copy(alpha = 0.78f * (0.4f + 0.6f * gold))
            } else {
                scheme.outline.copy(alpha = 0.55f)
            },
            label = "holiday.switch.border",
        )

        val interactionModifier = if (onCheckedChange != null) {
            Modifier.toggleable(
                value = checked,
                enabled = enabled,
                role = Role.Switch,
                onValueChange = onCheckedChange,
            )
        } else {
            Modifier
        }

        val density = LocalDensity.current
        val trackW = 52.dp
        val trackH = 32.dp
        val thumbSize = 24.dp
        val pad = 4.dp
        val travelPx = with(density) { (trackW - thumbSize - pad * 2).toPx() }

        Box(
            modifier = modifier
                .width(trackW)
                .height(trackH)
                .alpha(if (enabled) 1f else 0.45f)
                .clip(CircleShape)
                .background(Brush.horizontalGradient(listOf(trackStart, trackEnd)), CircleShape)
                .border(1.2.dp, trackBorder, CircleShape)
                .then(interactionModifier)
                .padding(pad),
            contentAlignment = Alignment.CenterStart,
        ) {
            Box(
                modifier = Modifier
                    .offset { IntOffset((thumbProgress * travelPx).roundToInt(), 0) }
                    .size(thumbSize)
                    .drawBehind {
                        if (checked && gold > 0.05f) {
                            drawCircle(
                                color = ChampagneGoldBright.copy(alpha = 0.28f * gold),
                                radius = size.minDimension * 0.68f,
                            )
                        }
                    }
                    .clip(CircleShape)
                    .background(SnowWarmWhite, CircleShape)
                    .border(
                        width = if (checked) 1.5.dp else 1.dp,
                        color = if (checked) goldColor else scheme.outlineVariant,
                        shape = CircleShape,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                if (checked) {
                    Icon(
                        Lucide.Check,
                        contentDescription = null,
                        modifier = Modifier.size(13.dp),
                        tint = if (dark) Color(0xFF0A3A22) else scheme.primary,
                    )
                }
            }
        }
    }

@Composable
private fun FestiveSliderImpl(
    value: Float,
    onValueChange: (Float) -> Unit,
    modifier: Modifier,
    valueRange: ClosedFloatingPointRange<Float>,
    enabled: Boolean,
    onValueChangeFinished: (() -> Unit)?,
) {
        val scheme = MaterialTheme.colorScheme
        val design = LocalDesign.current
        val dark = scheme.surface.luminance() < 0.5f
        val gold = design.param(PARAM_GOLD, 0.75f)
        val frost = design.param(PARAM_FROST, 0.65f)
        val goldColor = goldAccentColor(dark)

        val span = (valueRange.endInclusive - valueRange.start).takeIf { it > 0f } ?: 1f
        val safeEnd = valueRange.endInclusive.coerceAtLeast(valueRange.start)
        val clampedValue = value.coerceIn(valueRange.start, safeEnd)
        val fraction = ((clampedValue - valueRange.start) / span).coerceIn(0f, 1f)

        val latestOnChange by rememberUpdatedState(onValueChange)
        val latestOnFinished by rememberUpdatedState(onValueChangeFinished)
        val latestRange by rememberUpdatedState(valueRange)
        val density = LocalDensity.current
        val thumbRadiusPx = with(density) { 11.dp.toPx() }
        var widthPx by remember { mutableFloatStateOf(1f) }

        fun valueForX(x: Float): Float {
            val usable = (widthPx - thumbRadiusPx * 2f).coerceAtLeast(1f)
            val f = ((x - thumbRadiusPx) / usable).coerceIn(0f, 1f)
            return latestRange.start + f * (latestRange.endInclusive - latestRange.start)
        }

        val trackInactive = scheme.surfaceContainerHighest
        val trackActiveStart = scheme.primary
        val trackActiveEnd = lerp(scheme.primary, goldColor, 0.28f * gold)

        Box(
            modifier = modifier
                .fillMaxWidth()
                .height(36.dp)
                .alpha(if (enabled) 1f else 0.45f)
                .onSizeChanged { widthPx = it.width.toFloat().coerceAtLeast(1f) }
                .semantics {
                    progressBarRangeInfo = ProgressBarRangeInfo(clampedValue, valueRange.start..safeEnd)
                    if (enabled) {
                        setProgress { target ->
                            val clamped = target.coerceIn(valueRange.start, safeEnd)
                            latestOnChange(clamped)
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
            contentAlignment = Alignment.Center,
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val cy = size.height * 0.5f
                val startX = thumbRadiusPx
                val endX = (size.width - thumbRadiusPx).coerceAtLeast(startX)
                val thumbX = startX + (endX - startX) * fraction
                val trackH = 6.dp.toPx()

                // Inactive frosted winter track.
                drawLine(
                    color = trackInactive,
                    start = Offset(startX, cy),
                    end = Offset(endX, cy),
                    strokeWidth = trackH,
                    cap = StrokeCap.Round,
                )

                // Active evergreen-to-gold track.
                if (thumbX > startX) {
                    drawLine(
                        brush = Brush.horizontalGradient(
                            colors = listOf(trackActiveStart, trackActiveEnd),
                            startX = startX,
                            endX = thumbX,
                        ),
                        start = Offset(startX, cy),
                        end = Offset(thumbX, cy),
                        strokeWidth = trackH,
                        cap = StrokeCap.Round,
                    )
                    if (frost > 0.05f) {
                        drawLine(
                            color = Color.White.copy(alpha = (if (dark) 0.22f else 0.42f) * frost),
                            start = Offset(startX, cy - trackH * 0.22f),
                            end = Offset(thumbX, cy - trackH * 0.22f),
                            strokeWidth = 1.2.dp.toPx(),
                            cap = StrokeCap.Round,
                        )
                    }
                }

                // Warm golden halo behind thumb.
                if (gold > 0.05f) {
                    drawCircle(
                        brush = Brush.radialGradient(
                            colors = listOf(
                                ChampagneGoldBright.copy(alpha = (if (dark) 0.36f else 0.32f) * gold),
                                Color.Transparent,
                            ),
                            center = Offset(thumbX, cy),
                            radius = thumbRadiusPx * 1.65f,
                        ),
                        radius = thumbRadiusPx * 1.65f,
                        center = Offset(thumbX, cy),
                    )
                }

                // Snow-white thumb with warm golden rim.
                drawCircle(
                    color = SnowWarmWhite,
                    radius = thumbRadiusPx * 0.92f,
                    center = Offset(thumbX, cy),
                )
                drawCircle(
                    color = goldColor,
                    radius = thumbRadiusPx * 0.92f,
                    center = Offset(thumbX, cy),
                    style = Stroke(width = 2.dp.toPx()),
                )
                drawCircle(
                    color = scheme.primary,
                    radius = thumbRadiusPx * 0.34f,
                    center = Offset(thumbX, cy),
                )
            }
        }
    }

@Composable
private fun FestiveSlideToConfirmImpl(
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
        val dark = scheme.surface.luminance() < 0.5f
        val gold = design.param(PARAM_GOLD, 0.75f)
        val frost = design.param(PARAM_FROST, 0.65f)
        val shapes = design.shapes
        val goldColor = goldAccentColor(dark)
        val latestOnConfirm by rememberUpdatedState(onConfirm)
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

        val trackFill by animateColorAsState(
            targetValue = if (confirmed) tones.success.subtle else scheme.surfaceContainerHigh,
            label = "holiday.slide.track",
        )
        val thumbFill by animateColorAsState(
            targetValue = if (confirmed) tones.success.base else scheme.primary,
            label = "holiday.slide.thumb",
        )
        val trackBorder = Brush.linearGradient(
            colors = listOf(
                FrostWhite.copy(alpha = (if (dark) 0.25f else 0.75f) * frost),
                goldColor.copy(alpha = 0.58f * (0.35f + 0.65f * gold)),
                scheme.outlineVariant.copy(alpha = 0.5f),
            ),
        )
        val thumbRim = Brush.verticalGradient(
            colors = listOf(
                ChampagneGoldBright.copy(alpha = 0.9f * (0.4f + 0.6f * gold)),
                goldColor.copy(alpha = 0.7f * (0.4f + 0.6f * gold)),
            ),
        )

        Box(
            modifier = modifier
                .fillMaxWidth()
                .height(52.dp)
                .alpha(if (enabled || confirmed) 1f else 0.48f)
                .clip(shapes.pill)
                .background(trackFill)
                .drawBehind {
                    val p = progress.value.coerceIn(0f, 1f)
                    if (p > 0.01f && !confirmed) {
                        val trailW = (padPx + thumbPx * 0.5f + p * trackWidthPx).coerceAtMost(size.width)
                        drawRect(
                            brush = Brush.horizontalGradient(
                                colors = listOf(
                                    scheme.primary.copy(alpha = if (dark) 0.24f else 0.16f),
                                    goldColor.copy(alpha = (if (dark) 0.24f else 0.22f) * gold),
                                ),
                                startX = 0f,
                                endX = trailW,
                            ),
                            size = Size(trailW, size.height),
                        )
                    }
                    if (frost > 0.05f) {
                        drawRect(
                            brush = Brush.verticalGradient(
                                colors = listOf(
                                    Color.White.copy(alpha = (if (dark) 0.12f else 0.42f) * frost),
                                    Color.Transparent,
                                ),
                                startY = 0f,
                                endY = size.height * 0.42f,
                            ),
                        )
                    }
                }
                .border(1.15.dp, trackBorder, shapes.pill)
                .onSizeChanged { trackWidthPx = (it.width - thumbPx - padPx * 2f).coerceAtLeast(1f) },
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
                    .offset { IntOffset((progress.value * trackWidthPx).roundToInt(), 0) }
                    .size(44.dp)
                    .clip(shapes.pill)
                    .background(thumbFill)
                    .border(1.5.dp, thumbRim, shapes.pill)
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
                            scope.launch { progress.snapTo((progress.value + drag / trackWidthPx).coerceIn(0f, 1f)) }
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

@Composable
private fun FestiveProgressTrackImpl(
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
    val dark = scheme.surface.luminance() < 0.5f
    val gold = design.param(PARAM_GOLD, 0.75f)
    val frost = design.param(PARAM_FROST, 0.65f)
    val cornerScale = design.config.cornerScale
    val borderScale = design.config.borderScale
    val goldColor = goldAccentColor(dark)
    val ink = scheme.onSurface

    val clamped = progress.coerceIn(0f, 1f)
    val extra = if (threshold != null || marker != null) 8.dp else 0.dp
    val frostedTrack = lerp(trackColor, if (dark) Color(0xFF15261E) else SnowWarmWhite, if (dark) 0.28f else 0.42f)
    val fillEnd = lerp(color, ChampagneGoldBright, (if (dark) 0.26f else 0.20f) * gold)
    val clipPath = remember { Path() }

    Canvas(modifier.fillMaxWidth().height(height + extra)) {
        if (size.width <= 0f || size.height <= 0f) return@Canvas
        val h = height.toPx()
        val top = (size.height - h) / 2f
        val r = (h / 2f) * cornerScale.coerceIn(0f, 1f)
        val radius = CornerRadius(r, r)

        // Warm frosted winter capsule track.
        drawRoundRect(
            color = frostedTrack,
            topLeft = Offset(0f, top),
            size = Size(size.width, h),
            cornerRadius = radius,
        )
        if (frost > 0.04f) {
            clipPath.reset()
            clipPath.addRoundRect(RoundRect(0f, top, size.width, top + h, radius))
            clipPath(clipPath) {
                drawRect(
                    brush = Brush.verticalGradient(
                        colors = listOf(
                            FrostWhite.copy(alpha = (if (dark) 0.10f else 0.48f) * frost),
                            Color.Transparent,
                        ),
                        startY = top,
                        endY = top + h * 0.55f,
                    ),
                    topLeft = Offset(0f, top),
                    size = Size(size.width, h * 0.55f),
                )
            }
        }

        // Luminous festive progress fill with subtle diagonal candy-ribbon/frost sheen.
        if (clamped > 0f) {
            val fillW = (size.width * clamped).coerceIn(h.coerceAtMost(size.width), size.width)
            clipPath.reset()
            clipPath.addRoundRect(RoundRect(0f, top, fillW, top + h, radius))
            clipPath(clipPath) {
                drawRect(
                    brush = Brush.horizontalGradient(
                        colors = listOf(color, fillEnd),
                        startX = 0f,
                        endX = fillW,
                    ),
                    topLeft = Offset(0f, top),
                    size = Size(fillW, h),
                )
                if (frost > 0.04f) {
                    val stripeStep = (h * 1.45f).coerceAtLeast(10.dp.toPx())
                    val stripeWidth = (h * 0.36f).coerceAtLeast(2.2.dp.toPx())
                    val stripeColor = FrostWhite.copy(alpha = (if (dark) 0.18f else 0.28f) * frost)
                    var x = -h
                    while (x < fillW + h) {
                        drawLine(
                            color = stripeColor,
                            start = Offset(x, top + h),
                            end = Offset(x + h * 0.85f, top),
                            strokeWidth = stripeWidth,
                        )
                        x += stripeStep
                    }
                    drawRect(
                        brush = Brush.verticalGradient(
                            colors = listOf(
                                Color.White.copy(alpha = (if (dark) 0.24f else 0.38f) * frost),
                                Color.Transparent,
                            ),
                            startY = top,
                            endY = top + h * 0.48f,
                        ),
                        topLeft = Offset(0f, top),
                        size = Size(fillW, h * 0.48f),
                    )
                }
            }
        }

        // Delicate golden capsule rim framing the entire winter track.
        if (borderScale > 0.02f) {
            val strokePx = (0.95f * borderScale).coerceIn(0.55f, 1.8f).dp.toPx()
            val half = strokePx * 0.5f
            val innerW = (size.width - strokePx).coerceAtLeast(0f)
            val innerH = (h - strokePx).coerceAtLeast(0f)
            if (innerW > 0f && innerH > 0f) {
                drawRoundRect(
                    brush = Brush.linearGradient(
                        colors = listOf(
                            goldColor.copy(alpha = (if (dark) 0.44f else 0.50f) * (0.35f + 0.65f * gold)),
                            FrostWhite.copy(alpha = (if (dark) 0.20f else 0.62f) * frost),
                            goldColor.copy(alpha = (if (dark) 0.36f else 0.42f) * (0.35f + 0.65f * gold)),
                        ),
                        start = Offset(0f, top),
                        end = Offset(size.width, top + h),
                    ),
                    topLeft = Offset(half, top + half),
                    size = Size(innerW, innerH),
                    cornerRadius = CornerRadius((r - half).coerceAtLeast(0f), (r - half).coerceAtLeast(0f)),
                    style = Stroke(width = strokePx),
                )
            }
        }

        // Warm gold-haloed threshold tick.
        threshold?.let { t ->
            val x = (size.width * t.coerceIn(0f, 1f)).coerceIn(2.dp.toPx(), (size.width - 2.dp.toPx()).coerceAtLeast(2.dp.toPx()))
            val cap = 1.5.dp.toPx()
            drawLine(haloColor, Offset(x, cap), Offset(x, size.height - cap), 7.dp.toPx(), StrokeCap.Round)
            if (gold > 0.04f) {
                drawLine(
                    color = ChampagneGoldBright.copy(alpha = (if (dark) 0.55f else 0.58f) * (0.35f + 0.65f * gold)),
                    start = Offset(x, cap),
                    end = Offset(x, size.height - cap),
                    strokeWidth = 5.dp.toPx(),
                    cap = StrokeCap.Round,
                )
            }
            drawLine(
                color = lerp(ink, goldColor, if (dark) 0.55f else 0.32f),
                start = Offset(x, cap),
                end = Offset(x, size.height - cap),
                strokeWidth = 2.6.dp.toPx(),
                cap = StrokeCap.Round,
            )
        }

        marker?.let { m ->
            val rad = 4.dp.toPx()
            val edge = (h / 2f).coerceAtMost(size.width * 0.5f)
            val cx = (size.width * m.coerceIn(0f, 1f)).coerceIn(edge, (size.width - edge).coerceAtLeast(edge))
            val cy = size.height / 2f
            drawCircle(haloColor, rad + 2.5.dp.toPx(), Offset(cx, cy))
            drawCircle(SnowWarmWhite, rad, Offset(cx, cy))
            drawCircle(goldColor, rad, Offset(cx, cy), style = Stroke(width = 1.6.dp.toPx()))
            drawCircle(scheme.primary, rad * 0.36f, Offset(cx, cy))
        }
    }
}

@Composable
private fun FestiveSegmentedChromeImpl(
    modifier: Modifier,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.surface.luminance() < 0.5f
    val gold = design.param(PARAM_GOLD, 0.75f)
    val frost = design.param(PARAM_FROST, 0.65f)
    val borderScale = design.config.borderScale
    val shape = design.shapes.pill
    val goldColor = goldAccentColor(dark)

    val containerFill = if (dark) {
        lerp(scheme.surfaceContainerHigh, Color(0xFF10221A), 0.55f)
    } else {
        lerp(scheme.surfaceContainerLow, SnowWarmWhite, 0.62f)
    }
    val borderWidth = if (borderScale <= 0.02f) {
        0.dp
    } else {
        (1.1f * borderScale).coerceIn(0.6f, 2.2f).dp
    }
    val borderBrush = Brush.linearGradient(
        colors = listOf(
            lerp(scheme.outlineVariant, goldColor, 0.72f * gold).copy(alpha = if (dark) 0.58f else 0.68f),
            lerp(scheme.outlineVariant, FrostWhite, (if (dark) 0.35f else 0.75f) * frost).copy(alpha = if (dark) 0.45f else 0.80f),
            lerp(scheme.outlineVariant, goldColor, 0.62f * gold).copy(alpha = if (dark) 0.52f else 0.60f),
        ),
    )

    Box(
        modifier = modifier
            .clip(shape)
            .background(containerFill, shape)
            .drawBehind {
                if (frost > 0.04f && size.height > 0f) {
                    drawRect(
                        brush = Brush.verticalGradient(
                            colors = listOf(
                                FrostWhite.copy(alpha = (if (dark) 0.11f else 0.50f) * frost),
                                Color.Transparent,
                            ),
                            startY = 0f,
                            endY = size.height * 0.44f,
                        ),
                    )
                }
            }
            .then(if (borderWidth > 0.dp) Modifier.border(borderWidth, borderBrush, shape) else Modifier),
        content = content,
    )
}

@Composable
private fun FestiveSegmentedPillImpl(
    modifier: Modifier,
    fill: Color,
    borderColor: Color?,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.surface.luminance() < 0.5f
    val gold = design.param(PARAM_GOLD, 0.75f)
    val frost = design.param(PARAM_FROST, 0.65f)
    val borderScale = design.config.borderScale
    val shape = design.shapes.pill
    val goldColor = goldAccentColor(dark)

    val pillBrush = Brush.verticalGradient(
        colors = listOf(
            lerp(fill, if (dark) ChampagneGoldBright else SnowWarmWhite, (if (dark) 0.14f else 0.22f) * gold),
            fill,
        ),
    )
    val borderWidth = if (borderScale <= 0.02f && borderColor == null) {
        0.dp
    } else {
        (1.25f * borderScale.coerceAtLeast(0.5f)).coerceIn(0.65f, 2.2f).dp
    }
    val rimHighlight = ChampagneGoldBright.copy(alpha = (if (dark) 0.86f else 0.92f) * (0.4f + 0.6f * gold))
    val rimBase = borderColor?.let { lerp(it, goldColor, 0.55f * gold) }
        ?: goldColor.copy(alpha = (if (dark) 0.64f else 0.74f) * (0.35f + 0.65f * gold))
    val rimBrush = Brush.linearGradient(
        colors = listOf(
            rimHighlight,
            lerp(rimBase, FrostWhite.copy(alpha = rimBase.alpha), 0.28f * frost),
            rimBase,
        ),
    )

    Box(
        modifier = modifier
            .drawBehind {
                if (gold > 0.05f && size.width > 0f && size.height > 0f) {
                    val glowPad = 1.5.dp.toPx()
                    val r = (size.height * 0.5f) * design.config.cornerScale.coerceIn(0f, 1f)
                    drawRoundRect(
                        color = goldColor.copy(alpha = (if (dark) 0.14f else 0.16f) * gold),
                        topLeft = Offset(-glowPad, -glowPad),
                        size = Size(size.width + glowPad * 2f, size.height + glowPad * 2f),
                        cornerRadius = CornerRadius(r + glowPad, r + glowPad),
                    )
                }
            }
            .clip(shape)
            .background(pillBrush, shape)
            .drawBehind {
                if (frost > 0.04f && size.height > 0f) {
                    drawRect(
                        brush = Brush.verticalGradient(
                            colors = listOf(
                                FrostWhite.copy(alpha = (if (dark) 0.16f else 0.38f) * frost),
                                Color.Transparent,
                            ),
                            startY = 0f,
                            endY = size.height * 0.55f,
                        ),
                    )
                }
            }
            .then(if (borderWidth > 0.dp) Modifier.border(borderWidth, rimBrush, shape) else Modifier),
    )
}

object HolidayBarNavRenderer : NavBarRenderer {
    override val id = HOLIDAY_BAR_NAV_ID
    override val label = "Holiday Bar"
    override val params = listOf(ParamFrost, ParamGold)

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
        val dark = scheme.surface.luminance() < 0.5f
        val frost = design.param(PARAM_FROST, 0.65f)
        val gold = design.param(PARAM_GOLD, 0.75f)
        val goldColor = goldAccentColor(dark)

        val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)
        val barShape = design.shapes.pill
        val barBg = lerp(
            scheme.surfaceContainerHigh,
            if (dark) Color(0xFF12231B) else SnowWarmWhite,
            if (dark) 0.35f else 0.55f,
        ).copy(alpha = if (dark) 0.96f else 0.97f)

        val barRimWidth = if (design.config.borderScale <= 0.02f) {
            0.dp
        } else {
            (1.1f * design.config.borderScale).coerceIn(0.6f, 2.2f).dp
        }
        val barRimBrush = Brush.verticalGradient(
            colors = listOf(
                lerp(
                    scheme.outlineVariant,
                    FrostWhite,
                    (if (dark) 0.42f else 0.75f) * frost,
                ).copy(alpha = if (dark) 0.65f else 0.9f),
                lerp(
                    scheme.outlineVariant,
                    goldColor,
                    0.7f * gold,
                ).copy(alpha = if (dark) 0.52f else 0.62f),
            ),
        )

        val restPillFill = if (dark) {
            lerp(scheme.primaryContainer, Color(0xFF1A4331), 0.35f).copy(alpha = 0.72f)
        } else {
            scheme.primaryContainer.copy(alpha = 0.84f)
        }
        val restPillGoldRim = goldColor.copy(alpha = (if (dark) 0.58f else 0.65f) * (0.35f + 0.65f * gold))
        val activeGoldRim = ChampagneGoldBright.copy(alpha = (if (dark) 0.9f else 0.95f) * (0.4f + 0.6f * gold))
        val activeTint = if (dark) scheme.primary else scheme.onPrimaryContainer
        val inactiveTint = scheme.onSurfaceVariant

        val latestPosition by rememberUpdatedState(position)
        val latestLift by rememberUpdatedState(lift)
        val latestVelocity by rememberUpdatedState(dragVelocity)
        val cornerScale = design.config.cornerScale

        M3Surface(
            modifier = modifier
                .padding(horizontal = 12.dp)
                .widthIn(max = maxWidth)
                .fillMaxWidth()
                .height(FloatingNavBarHeight),
            shape = barShape,
            color = barBg,
            shadowElevation = (10f * design.config.shadowScale).coerceAtLeast(0f).dp,
            tonalElevation = 2.dp,
        ) {
            Box(
                Modifier
                    .fillMaxSize()
                    .then(if (barRimWidth > 0.dp) Modifier.border(barRimWidth, barRimBrush, barShape) else Modifier)
                    .then(trackModifier),
            ) {
                Box(
                    Modifier
                        .fillMaxSize()
                        .drawBehind {
                            val count = tabs.size
                            if (count <= 0) return@drawBehind

                            // Crisp winter snow-frost shimmer along the top rim of the dock.
                            if (frost > 0.04f) {
                                val topSheenH = size.height * 0.32f
                                drawRect(
                                    brush = Brush.verticalGradient(
                                        colors = listOf(
                                            FrostWhite.copy(alpha = (if (dark) 0.14f else 0.52f) * frost),
                                            Color.Transparent,
                                        ),
                                        startY = 0f,
                                        endY = topSheenH,
                                    ),
                                    topLeft = Offset.Zero,
                                    size = Size(size.width, topSheenH),
                                )
                            }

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

                            // Soft warm golden glow behind the active indicator pill.
                            if (gold > 0.05f) {
                                val glowPad = 2.dp.toPx()
                                drawRoundRect(
                                    color = goldColor.copy(alpha = (if (dark) 0.14f else 0.18f) * gold * (1f + activeMotion * 0.35f)),
                                    topLeft = Offset(left - glowPad, top - glowPad),
                                    size = Size(pillW + glowPad * 2f, pillH + glowPad * 2f),
                                    cornerRadius = CornerRadius(r + glowPad, r + glowPad),
                                )
                            }

                            val fillAlpha = restPillFill.alpha * (1f - liftNow * 0.28f)
                            drawRoundRect(
                                color = restPillFill.copy(alpha = fillAlpha),
                                topLeft = Offset(left, top),
                                size = Size(pillW, pillH),
                                cornerRadius = radius,
                            )

                            // Top warm-frost specular sheen inside the active pill.
                            val sheenAlpha = ((0.12f + liftNow * 0.12f) * (0.35f + 0.65f * frost)).coerceIn(0f, 0.26f)
                            if (sheenAlpha > 0.004f) {
                                drawRoundRect(
                                    brush = Brush.verticalGradient(
                                        colors = listOf(
                                            Color.White.copy(alpha = sheenAlpha),
                                            Color.Transparent,
                                        ),
                                        startY = top,
                                        endY = top + pillH * 0.68f,
                                    ),
                                    topLeft = Offset(left, top),
                                    size = Size(pillW, pillH),
                                    cornerRadius = radius,
                                )
                            }

                            // Warm champagne-gold border rim around the sliding pill.
                            val rimColor = lerp(restPillGoldRim, activeGoldRim, activeMotion)
                            drawRoundRect(
                                brush = Brush.linearGradient(
                                    colors = listOf(
                                        rimColor,
                                        lerp(rimColor, FrostWhite.copy(alpha = rimColor.alpha), 0.3f * frost),
                                        rimColor,
                                    ),
                                    start = Offset(left, top),
                                    end = Offset(left + pillW, top + pillH),
                                ),
                                topLeft = Offset(left, top),
                                size = Size(pillW, pillH),
                                cornerRadius = radius,
                                style = Stroke(width = (1.15.dp + (activeMotion * 0.45f).dp).toPx()),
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
