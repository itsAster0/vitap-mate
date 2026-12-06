package vitapmate.themes.notebook

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.*
import vitapmate.ui.AppPalette
import vitapmate.ui.ButtonSize
import vitapmate.ui.Tone
import vitapmate.ui.system.ActionPhase
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.ButtonKind
import vitapmate.ui.system.ControlRenderer
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.DesignPreset
import vitapmate.ui.system.FONT_SERIF
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.MOTION_GENTLE
import vitapmate.ui.system.PreviewKind
import vitapmate.ui.system.ResolvedDesign
import vitapmate.ui.system.SurfaceRenderer
import vitapmate.ui.system.SurfaceRole
import vitapmate.ui.system.ThemePack
import vitapmate.ui.system.ThemePalette
import vitapmate.ui.system.ThemeParam

const val NOTEBOOK_PACK_ID = "notebook"
const val NOTEBOOK_PAPER_SURFACE_ID = "notebook_paper"
const val NOTEBOOK_INK_CONTROLS_ID = "notebook_ink"
const val NOTEBOOK_TABS_NAV_ID = "notebook_tabs"
const val NOTEBOOK_GRID_ATMOSPHERE_ID = "notebook_grid"
const val CAMPUS_PAPER_PALETTE_ID = "campus_paper"

const val PARAM_LINES = "notebook.lines"
const val PARAM_HIGHLIGHTER = "notebook.highlighter"
const val PARAM_INK = "notebook.ink"
const val PARAM_WARMTH = "notebook.warmth"

internal const val DEFAULT_LINES = 0.55f
internal const val DEFAULT_HIGHLIGHTER = 0.70f
internal const val DEFAULT_INK = 0.60f
internal const val DEFAULT_WARMTH = 0.55f

val ParamLines = ThemeParam(PARAM_LINES, "Ruled lines", DEFAULT_LINES, 0f, 1f)
val ParamHighlighter = ThemeParam(PARAM_HIGHLIGHTER, "Highlighter", DEFAULT_HIGHLIGHTER, 0f, 1f)
val ParamInk = ThemeParam(PARAM_INK, "Ink weight", DEFAULT_INK, 0f, 1f)
val ParamWarmth = ThemeParam(PARAM_WARMTH, "Paper warmth", DEFAULT_WARMTH, 0f, 1f)

internal val InkNavy = Color(0xFF1B365D)
internal val MarginRed = Color(0xFFC93B3B)
internal val HighlighterGold = Color(0xFFD99B00)
internal val PaperCream = Color(0xFFFAF6EE)
internal val PaperWhite = Color(0xFFFFFDF8)
internal val PaperAged = Color(0xFFF4EDE0)
internal val EspressoInk = Color(0xFF1A1916)
internal val Chalkboard = Color(0xFF121917)
internal val ChalkCream = Color(0xFFF1EDE2)
internal val ChalkBlue = Color(0xFF7CC6FE)
internal val ChalkCoral = Color(0xFFF28482)
internal val ChalkYellow = Color(0xFFF6BD60)

/** Brighter marker yellow for translucent washes: the gold tertiary turns muddy when thinned on cream. */
private val MarkerYellow = Color(0xFFFFC31F)
private val RuleBlue = Color(0xFF7FA7D4)

/**
 * Notebook theme pack: a hand-kept college notebook by day (cream paper, fountain-pen navy, crimson
 * margin, gold highlighter) and a cozy midnight chalkboard by night (slate green, chalk pastels).
 */
object NotebookPack : ThemePack {
    override val id = NOTEBOOK_PACK_ID

    override val preset = DesignPreset(
        id = NOTEBOOK_PACK_ID,
        label = "Notebook",
        tagline = "Ruled paper, fountain ink & highlighter",
        badge = "Paper",
        config = DesignConfig(
            presetId = NOTEBOOK_PACK_ID,
            surfaceId = NOTEBOOK_PAPER_SURFACE_ID,
            controlsId = NOTEBOOK_INK_CONTROLS_ID,
            navBarId = NOTEBOOK_TABS_NAV_ID,
            atmosphereId = NOTEBOOK_GRID_ATMOSPHERE_ID,
            paletteId = CAMPUS_PAPER_PALETTE_ID,
            fontId = FONT_SERIF,
            motionId = MOTION_GENTLE,
            cornerScale = 1f,
            borderScale = 1f,
            shadowScale = 1f,
            atmosphereIntensity = 0.6f,
            params = mapOf(
                PARAM_LINES to DEFAULT_LINES,
                PARAM_HIGHLIGHTER to DEFAULT_HIGHLIGHTER,
                PARAM_INK to DEFAULT_INK,
                PARAM_WARMTH to DEFAULT_WARMTH,
            ),
        ),
        previewPrimary = InkNavy,
        previewSurface = PaperCream,
        previewAccent = MarginRed,
        previewKind = PreviewKind.Flat,
    )

    override val surfaces = listOf(NotebookPaperSurfaceRenderer)
    override val controls = listOf(NotebookInkControlRenderer)
    override val navBars = listOf(NotebookTabsNavBarRenderer)
    override val atmospheres = listOf(NotebookAtmosphere)
    override val palettes = listOf(CampusPaperPalette)
}

val CampusPaperPalette = ThemePalette(
    id = CAMPUS_PAPER_PALETTE_ID,
    label = "Paper & Chalk",
    primarySwatch = InkNavy,
    accentSwatch = MarginRed,
    surfaceSwatch = PaperCream,
    resolve = ::campusPaperColorScheme,
)

private fun campusPaperColorScheme(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val scheme = if (!dark) {
        lightColorScheme(
            primary = InkNavy,
            onPrimary = Color.White,
            primaryContainer = Color(0xFFD9E3F2),
            onPrimaryContainer = Color(0xFF0D1E37),
            inversePrimary = Color(0xFFA9C8F2),
            secondary = MarginRed,
            onSecondary = Color.White,
            secondaryContainer = Color(0xFFEAE1CE),
            onSecondaryContainer = InkNavy,
            tertiary = HighlighterGold,
            onTertiary = Color(0xFF2B1F00),
            tertiaryContainer = Color(0xFFFCEBB8),
            onTertiaryContainer = Color(0xFF3A2900),
            background = Color(0xFFF3ECE0),
            onBackground = EspressoInk,
            surface = Color(0xFFF3ECE0),
            onSurface = EspressoInk,
            surfaceVariant = Color(0xFFE8DFCD),
            onSurfaceVariant = Color(0xFF4D4940),
            surfaceTint = InkNavy,
            inverseSurface = Color(0xFF2E2C27),
            inverseOnSurface = Color(0xFFF6F1E6),
            error = Color(0xFFB3261E),
            onError = Color.White,
            errorContainer = Color(0xFFF9DEDC),
            onErrorContainer = Color(0xFF410E0B),
            outline = Color(0xFF7D766A),
            outlineVariant = Color(0xFFD0C5B0),
            scrim = Color.Black,
            surfaceBright = PaperWhite,
            surfaceDim = Color(0xFFE4DAC7),
            surfaceContainerLowest = PaperWhite,
            surfaceContainerLow = Color(0xFFF7F1E5),
            surfaceContainer = Color(0xFFEEE6D6),
            surfaceContainerHigh = Color(0xFFE7DEC9),
            surfaceContainerHighest = Color(0xFFDFD5BE),
        )
    } else {
        val bg = if (pureBlack) Color.Black else Chalkboard
        val lowest = if (pureBlack) Color.Black else Color(0xFF0D1311)
        val low = if (pureBlack) Color(0xFF121B18) else Color(0xFF1A2421)
        val mid = if (pureBlack) Color(0xFF17231F) else Color(0xFF1F2B27)
        val high = if (pureBlack) Color(0xFF1E2D28) else Color(0xFF25342F)
        val highest = if (pureBlack) Color(0xFF263832) else Color(0xFF2D3E38)
        darkColorScheme(
            primary = ChalkBlue,
            onPrimary = Color(0xFF00314F),
            primaryContainer = Color(0xFF1C4867),
            onPrimaryContainer = Color(0xFFD4ECFF),
            inversePrimary = InkNavy,
            secondary = ChalkCoral,
            onSecondary = Color(0xFF4D1011),
            secondaryContainer = Color(0xFF243530),
            onSecondaryContainer = Color(0xFFE6F0EC),
            tertiary = ChalkYellow,
            onTertiary = Color(0xFF3D2A00),
            tertiaryContainer = Color(0xFF5A4311),
            onTertiaryContainer = Color(0xFFFFE3B0),
            background = bg,
            onBackground = ChalkCream,
            surface = bg,
            onSurface = ChalkCream,
            surfaceVariant = Color(0xFF2C3A35),
            onSurfaceVariant = Color(0xFFBCC3B9),
            surfaceTint = ChalkBlue,
            inverseSurface = ChalkCream,
            inverseOnSurface = Color(0xFF1B2320),
            error = Color(0xFFFFB4AB),
            onError = Color(0xFF690005),
            errorContainer = Color(0xFF93000A),
            onErrorContainer = Color(0xFFFFDAD6),
            outline = Color(0xFF86918A),
            outlineVariant = Color(0xFF34433E),
            scrim = Color.Black,
            surfaceBright = Color(0xFF30403A),
            surfaceDim = bg,
            surfaceContainerLowest = lowest,
            surfaceContainerLow = low,
            surfaceContainer = mid,
            surfaceContainerHigh = high,
            surfaceContainerHighest = highest,
        )
    }
    val accent = Tone(
        base = scheme.primary,
        subtle = if (dark) Color(0xFF1B3446) else Color(0xFFE3EAF5),
        onSubtle = scheme.onPrimaryContainer,
    )
    return scheme to AppPalette.fromSeed(scheme, dark, accent, InkNavy)
}

internal fun ColorScheme.isDark(): Boolean = surface.luminance() < 0.5f

internal fun marginColor(dark: Boolean): Color = if (dark) ChalkCoral else MarginRed

internal fun highlighterColor(dark: Boolean): Color = if (dark) ChalkYellow else MarkerYellow

internal fun ruleColor(dark: Boolean): Color = if (dark) ChalkCream else RuleBlue

/** Paper a control sits on: bright sheet by day, a slightly lifted slate by night. */
internal fun paperColor(scheme: ColorScheme, dark: Boolean): Color =
    if (dark) scheme.surfaceContainerHigh else PaperWhite

/** Fountain-pen (or chalk) stroke colour; [ink] deepens it from a faint pencil line to full ink. */
internal fun inkLine(scheme: ColorScheme, dark: Boolean, ink: Float): Color = if (dark) {
    lerp(scheme.outlineVariant, ChalkCream, 0.22f + 0.42f * ink)
} else {
    lerp(scheme.outlineVariant, InkNavy, 0.32f + 0.5f * ink)
}

/** Ink border width for [base] dp, following `notebook.ink` and the global border scale. */
internal fun inkWidth(design: ResolvedDesign, base: Float): Dp {
    val scale = design.config.borderScale
    if (scale <= 0.02f) return 0.dp
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    return (base * (0.7f + 0.6f * ink) * scale).coerceIn(0.5f, 2.6f).dp
}

object NotebookPaperSurfaceRenderer : SurfaceRenderer {
    override val id = NOTEBOOK_PAPER_SURFACE_ID
    override val label = "Campus Paper"
    override val params = listOf(ParamLines, ParamInk, ParamWarmth)

    @Composable
    override fun containerShape(role: SurfaceRole, fallback: Shape): Shape {
        val shapes = LocalDesign.current.shapes
        if (shapes.scale <= 0.02f) return fallback
        return when (role) {
            SurfaceRole.Card, SurfaceRole.Dialog, SurfaceRole.TilePrimary ->
                NotebookPaperShape(corner = shapes.cornerRadius(8.dp), dogEar = 14.dp)
            SurfaceRole.Tile, SurfaceRole.Toast -> NotebookPaperShape(corner = shapes.cornerRadius(8.dp))
            SurfaceRole.Panel, SurfaceRole.Chip -> NotebookPaperShape(corner = shapes.cornerRadius(6.dp))
            else -> fallback
        }
    }

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape = when (role) {
        BadgeRole.Hero, BadgeRole.Status, BadgeRole.Watermark -> DefaultRubberStampShape
        BadgeRole.Icon, BadgeRole.Avatar -> NotebookPaperShape(corner = LocalDesign.current.shapes.cornerRadius(6.dp))
    }

    @Composable
    override fun Badge(
        role: BadgeRole,
        fill: Color,
        modifier: Modifier,
        variant: Int,
        borderColor: Color?,
        content: @Composable BoxScope.() -> Unit,
    ) = StampBadgeImpl(role, fill, modifier, variant, borderColor, content)

    @Composable
    override fun TopBarDecoration(modifier: Modifier) = RuledHeaderImpl(modifier)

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
    ) = PaperContainerImpl(role, modifier, shape, fill, borderColor, onClick, padding, content)
}

object NotebookInkControlRenderer : ControlRenderer {
    override val id = NOTEBOOK_INK_CONTROLS_ID
    override val label = "Fountain Ink"
    override val params = listOf(ParamInk, ParamHighlighter)

    @Composable
    override fun Button(
        onPress: (() -> Unit)?,
        modifier: Modifier,
        kind: ButtonKind,
        size: ButtonSize,
        prefix: ImageVector?,
        content: @Composable RowScope.() -> Unit,
    ) = InkButtonImpl(onPress, modifier, kind, size, prefix, content)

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
    ) = InkActionButtonImpl(phase, onPress, modifier, size, idleLabel, busyLabel, doneLabel, icon)

    @Composable
    override fun IconAction(
        onPress: (() -> Unit)?,
        label: String,
        modifier: Modifier,
        kind: IconActionKind,
        content: @Composable () -> Unit,
    ) = InkIconActionImpl(onPress, label, modifier, kind, content)

    @Composable
    override fun ChoiceChip(
        selected: Boolean,
        onClick: () -> Unit,
        label: String,
        modifier: Modifier,
        icon: ImageVector?,
        enabled: Boolean,
    ) = InkChoiceChipImpl(selected, onClick, label, modifier, icon, enabled)

    @Composable
    override fun Switch(
        checked: Boolean,
        onCheckedChange: ((Boolean) -> Unit)?,
        modifier: Modifier,
        enabled: Boolean,
    ) = InkSwitchImpl(checked, onCheckedChange, modifier, enabled)

    @Composable
    override fun Slider(
        value: Float,
        onValueChange: (Float) -> Unit,
        modifier: Modifier,
        valueRange: ClosedFloatingPointRange<Float>,
        enabled: Boolean,
        onValueChangeFinished: (() -> Unit)?,
    ) = RulerSliderImpl(value, onValueChange, modifier, valueRange, enabled, onValueChangeFinished)

    @Composable
    override fun SlideToConfirm(
        label: String,
        confirmedLabel: String,
        confirmed: Boolean,
        onConfirm: () -> Unit,
        modifier: Modifier,
        enabled: Boolean,
    ) = InkSlideToConfirmImpl(label, confirmedLabel, confirmed, onConfirm, modifier, enabled)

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
    ) = HighlighterTrackImpl(progress, color, modifier, height, trackColor, haloColor, threshold, marker)

    @Composable
    override fun SegmentedChrome(
        modifier: Modifier,
        content: @Composable BoxScope.() -> Unit,
    ) = IndexTabChromeImpl(modifier, content)

    @Composable
    override fun SegmentedPill(
        modifier: Modifier,
        fill: Color,
        borderColor: Color?,
    ) = IndexTabPillImpl(modifier, fill, borderColor)

    override fun iconOverride(featureId: String): ImageVector? = notebookIcon(featureId)

    @Composable
    override fun ThemedIcon(
        icon: ImageVector,
        contentDescription: String?,
        modifier: Modifier,
        tint: Color,
    ) = HighlightedIconImpl(icon, contentDescription, modifier, tint)
}
