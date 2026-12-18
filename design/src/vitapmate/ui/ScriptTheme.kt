package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import kotlin.math.abs
import vitapmate.core.DrawRecipe
import vitapmate.core.ThemeFont
import vitapmate.core.ThemeMotion
import vitapmate.core.ThemeParamSpec
import vitapmate.core.ThemeRecipe
import vitapmate.core.ThemeSeed
import vitapmate.core.ThemeSurfaceRole
import vitapmate.ui.system.AtmosphereRenderer
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.DesignPreset
import vitapmate.ui.system.FONT_MONO
import vitapmate.ui.system.FONT_SANS
import vitapmate.ui.system.FONT_SERIF
import vitapmate.ui.system.MOTION_EXPRESSIVE
import vitapmate.ui.system.MOTION_FLUID
import vitapmate.ui.system.MOTION_GENTLE
import vitapmate.ui.system.MOTION_SNAPPY
import vitapmate.ui.system.NavBarRenderer
import vitapmate.ui.system.ResolvedDesign
import vitapmate.ui.system.SurfaceRenderer
import vitapmate.ui.system.SurfaceRole
import vitapmate.ui.system.ThemeParam
import vitapmate.ui.system.ThemeRegistry
import vitapmate.ui.system.isReducedMotion
import vitapmate.ui.system.resolveDesign
import vitapmate.ui.system.seededColorScheme

// seededColorScheme gives every seed at least this much colour; a greyer one is faded after.
private const val MIN_SATURATION = 0.28f

/** A scripted theme as the app draws it: its colours, and what it paints behind surfaces and over the app. */
@Immutable
data class ScriptTheme(
    val scheme: ColorScheme,
    val tones: AppPalette,
    val surfaces: Map<ThemeSurfaceRole, DrawRecipe>,
    val atmosphere: DrawRecipe?,
)

/** The colours of this recipe; without a seed they stay the student's own, [scheme] and [tones]. */
fun ThemeRecipe.colors(dark: Boolean, scheme: ColorScheme, tones: AppPalette, pureBlack: Boolean = false): Pair<ColorScheme, AppPalette> {
    val (ownScheme, ownTones) = seed?.colors(dark, pureBlack) ?: (scheme to tones)
    val live = accent?.let { it.colors(dark, pureBlack).second.accentTone to it.toColor() } ?: return ownScheme to ownTones
    return ownScheme to AppPalette.fromSeed(ownScheme, dark, live.first, live.second)
}

/** This recipe drawn in [colors], as [ThemeRecipe.colors] makes them. */
fun ThemeRecipe.toScriptTheme(colors: Pair<ColorScheme, AppPalette>): ScriptTheme = ScriptTheme(
    scheme = colors.first,
    tones = colors.second,
    surfaces = surfaces.associate { it.role to it.recipe },
    atmosphere = atmosphere,
)

/**
 * [config] with this recipe's font, motion and scales where the student left [base]'s, the config
 * of the pack the theme stands in for; what they changed stays theirs.
 */
fun ThemeRecipe.applyTo(config: DesignConfig, base: DesignConfig = DesignConfig.Default): DesignConfig {
    fun <T> own(mine: T, theirs: T, recipe: T): T = if (mine == theirs) recipe else mine
    return config.copy(
        fontId = own(
            config.fontId,
            base.fontId,
            when (font) {
                ThemeFont.SANS -> FONT_SANS
                ThemeFont.MONO -> FONT_MONO
                ThemeFont.SERIF -> FONT_SERIF
            },
        ),
        motionId = own(
            config.motionId,
            base.motionId,
            when (motion) {
                ThemeMotion.EXPRESSIVE -> MOTION_EXPRESSIVE
                ThemeMotion.FLUID -> MOTION_FLUID
                ThemeMotion.SNAPPY -> MOTION_SNAPPY
                ThemeMotion.GENTLE -> MOTION_GENTLE
            },
        ),
        cornerScale = own(config.cornerScale, base.cornerScale, cornerScale.toFloat()),
        borderScale = own(config.borderScale, base.borderScale, borderScale.toFloat()),
        shadowScale = own(config.shadowScale, base.shadowScale, shadowScale.toFloat()),
        densityScale = own(config.densityScale, base.densityScale, densityScale.toFloat()),
    ).normalized()
}

/** Each slider's value as 0 to 1 of its range, as [DrawRecipeCanvas] takes them. */
fun List<ThemeParamSpec>.fractions(values: Map<String, Double>): Map<String, Float> = associate {
    val span = it.max - it.min
    val value = values[it.key] ?: it.defaultValue
    it.key to if (span > 0) ((value - it.min) / span).toFloat().coerceIn(0f, 1f) else 1f
}

private fun ThemeSeed.colors(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val seed = toColor()
    val own = seededColorScheme(seed, dark, pureBlack)
    val keep = chroma.toFloat() / MIN_SATURATION
    if (keep >= 1f) return own
    val scheme = own.first.faded(keep)
    val accent = own.second.accentTone.run { Tone(base.faded(keep), subtle.faded(keep), onSubtle.faded(keep)) }
    return scheme to AppPalette.fromSeed(scheme, dark, accent, seed)
}

/** The seed as a colour with its CAM16 hue, at [MIN_SATURATION] or more so the hue is there to read. */
internal fun ThemeSeed.toColor(): Color {
    val saturation = chroma.toFloat().coerceIn(MIN_SATURATION, 1f)
    // HSL's hues are not CAM16's, and there is no way back from one but to look.
    return List(360) { Color.hsl(it.toFloat(), saturation, 0.5f) }.minBy {
        val off = abs(cam16Hue(it.toArgb()) - hue).mod(360.0)
        minOf(off, 360 - off)
    }
}

/** [keep] of this colour's colour, as bright as before. */
private fun Color.faded(keep: Float): Color {
    val y = luminance()
    return lerp(Color(y, y, y, alpha, ColorSpaces.LinearSrgb).convert(ColorSpaces.Srgb), this, keep.coerceIn(0f, 1f))
}

/** Everything but the error colours, which have to stay red. */
private fun ColorScheme.faded(keep: Float): ColorScheme = copy(
    primary = primary.faded(keep),
    onPrimary = onPrimary.faded(keep),
    primaryContainer = primaryContainer.faded(keep),
    onPrimaryContainer = onPrimaryContainer.faded(keep),
    inversePrimary = inversePrimary.faded(keep),
    secondary = secondary.faded(keep),
    onSecondary = onSecondary.faded(keep),
    secondaryContainer = secondaryContainer.faded(keep),
    onSecondaryContainer = onSecondaryContainer.faded(keep),
    tertiary = tertiary.faded(keep),
    onTertiary = onTertiary.faded(keep),
    tertiaryContainer = tertiaryContainer.faded(keep),
    onTertiaryContainer = onTertiaryContainer.faded(keep),
    background = background.faded(keep),
    onBackground = onBackground.faded(keep),
    surface = surface.faded(keep),
    onSurface = onSurface.faded(keep),
    surfaceVariant = surfaceVariant.faded(keep),
    onSurfaceVariant = onSurfaceVariant.faded(keep),
    surfaceTint = surfaceTint.faded(keep),
    inverseSurface = inverseSurface.faded(keep),
    inverseOnSurface = inverseOnSurface.faded(keep),
    outline = outline.faded(keep),
    outlineVariant = outlineVariant.faded(keep),
    surfaceBright = surfaceBright.faded(keep),
    surfaceDim = surfaceDim.faded(keep),
    surfaceContainerLowest = surfaceContainerLowest.faded(keep),
    surfaceContainerLow = surfaceContainerLow.faded(keep),
    surfaceContainer = surfaceContainer.faded(keep),
    surfaceContainerHigh = surfaceContainerHigh.faded(keep),
    surfaceContainerHighest = surfaceContainerHighest.faded(keep),
)

/**
 * A scripted theme the shell has built, standing in for the app's own pack whose preset config is
 * [base], with the sliders it declares ([params]).
 */
@Immutable
data class WornTheme(val base: DesignConfig, val params: List<ThemeParamSpec>, val recipe: ThemeRecipe)

/** The scripted theme the shell built last; [AppTheme] wears it while the student's design is still its pack's. */
object ScriptThemes {
    var worn: WornTheme? by mutableStateOf(null)
}

/** The id a scripted theme takes for this preset: `liquid_glass` is `liquidglass`. */
val DesignPreset.scriptThemeId: String get() = id.replace("_", "")

/** The pack a scripted theme would stand in for: the student's preset, or for a saved mix the pack of its surface. */
fun ThemeRegistry.scriptBase(config: DesignConfig): DesignPreset? =
    presets.firstOrNull { it.id == config.presetId } ?: presets.firstOrNull { it.config.surfaceId == config.surfaceId }

/** Whether [theme]'s colours are the student's: they kept its pack's palette and picked no seed of their own. */
fun WornTheme.paints(config: DesignConfig): Boolean = config.customSeedArgb == null && config.paletteId == base.paletteId

/**
 * [own] as [theme] draws it: its font, motion and shapes, and its surfaces, nav bar and atmosphere
 * on the axes the student left at its pack's. The config stays the student's, so Theme Studio saves
 * only what they chose.
 */
fun WornTheme.dress(own: ResolvedDesign, theme: ScriptTheme, baseFont: FontFamily): ResolvedDesign {
    val config = own.config
    val look = resolveDesign(recipe.applyTo(config, base), own.registry, baseFont)
    val knobs = params.fractions(config.params.mapValues { it.value.toDouble() })
    val atmosphere = theme.atmosphere?.takeIf { config.atmosphereId == base.atmosphereId }
    val navBar = theme.surfaces[ThemeSurfaceRole.NAV_BAR]?.takeIf { config.navBarId == base.navBarId }
    return look.copy(
        config = config,
        surface = if (config.surfaceId == base.surfaceId) ScriptSurfaceRenderer(own.surface, theme.surfaces, knobs, look.config.borderScale) else own.surface,
        navBar = navBar?.let { ScriptNavBar(own.navBar, it, knobs) } ?: own.navBar,
        atmosphere = atmosphere?.let { ScriptAtmosphere(own.atmosphere, it, knobs, base.atmosphereIntensity) } ?: own.atmosphere,
    )
}

private val SurfaceRole.scripted: ThemeSurfaceRole
    get() = when (this) {
        SurfaceRole.Card -> ThemeSurfaceRole.CARD
        SurfaceRole.Panel -> ThemeSurfaceRole.PANEL
        SurfaceRole.Tile -> ThemeSurfaceRole.TILE
        SurfaceRole.TilePrimary -> ThemeSurfaceRole.TILE_PRIMARY
        SurfaceRole.Chip -> ThemeSurfaceRole.CHIP
        SurfaceRole.Dialog -> ThemeSurfaceRole.DIALOG
        SurfaceRole.Sheet -> ThemeSurfaceRole.SHEET
        SurfaceRole.Toast -> ThemeSurfaceRole.TOAST
        SurfaceRole.TopBar -> ThemeSurfaceRole.TOP_BAR
        SurfaceRole.Input -> ThemeSurfaceRole.INPUT
    }

// A top bar's recipe is drawn over this much of the bar; its rule is the last 6 dp, the slot it takes.
private val TopBarCanvas = 64.dp
private val TopBarRule = 6.dp

/**
 * The pack's surface ([native]) with what a script draws in it: the pack keeps its silhouettes and
 * badges, and the script paints each surface's fill. [knobs] are the sliders, 0 to 1 of their range.
 */
private class ScriptSurfaceRenderer(
    private val native: SurfaceRenderer,
    private val recipes: Map<ThemeSurfaceRole, DrawRecipe>,
    private val knobs: Map<String, Float>,
    private val borderScale: Float,
) : SurfaceRenderer {
    override val id: String get() = native.id
    override val label: String get() = native.label
    override val params: List<ThemeParam> get() = native.params

    @Composable
    override fun containerShape(role: SurfaceRole, fallback: Shape): Shape = native.containerShape(role, fallback)

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape = native.badgeShape(role, variant)

    /** A watermark badge has the script's watermark drawn in it, over the pack's fill. */
    @Composable
    override fun Badge(
        role: BadgeRole,
        fill: Color,
        modifier: Modifier,
        variant: Int,
        borderColor: Color?,
        content: @Composable BoxScope.() -> Unit,
    ) {
        val watermark = recipes[ThemeSurfaceRole.WATERMARK]?.takeIf { role == BadgeRole.Watermark }
        val drawn = if (watermark == null) modifier else modifier.drawRecipe(watermark, reducedMotion = isReducedMotion(), params = knobs)
        native.Badge(role, fill, drawn, variant, borderColor, content)
    }

    @Composable
    override fun TopBarDecoration(modifier: Modifier) {
        val recipe = recipes[ThemeSurfaceRole.TOP_BAR] ?: return native.TopBarDecoration(modifier)
        // The rule takes its slot under the bar and draws up over the bar's bottom.
        Spacer(
            modifier.fillMaxWidth().height(TopBarRule)
                .wrapContentHeight(Alignment.Bottom, unbounded = true).height(TopBarCanvas)
                .clipToBounds().drawRecipe(recipe, reducedMotion = isReducedMotion(), params = knobs),
        )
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
        val recipe = recipes[role.scripted]
        val m = modifier
            .clip(shape)
            .background(fill, shape)
            .then(if (recipe != null) Modifier.drawRecipe(recipe, reducedMotion = isReducedMotion(), params = knobs) else Modifier)
            .then(if (borderColor != null && borderScale > 0f) Modifier.border((1f * borderScale).coerceAtLeast(0.5f).dp, borderColor, shape) else Modifier)
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(padding)
        Box(m, content = content)
    }
}

/** The pack's nav bar ([native]) with a script's recipe painted on its track, under the tabs. */
private class ScriptNavBar(
    private val native: NavBarRenderer,
    private val recipe: DrawRecipe,
    private val knobs: Map<String, Float>,
) : NavBarRenderer {
    override val id: String get() = native.id
    override val label: String get() = native.label
    override val needsBackdrop: Boolean get() = native.needsBackdrop
    override val params: List<ThemeParam> get() = native.params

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
    ) = native.Draw(
        tabs,
        position,
        modifier,
        trackModifier.drawRecipe(recipe, reducedMotion = isReducedMotion(), params = knobs),
        lift,
        dragVelocity,
        filledIcon,
        itemModifier,
    )
}

/** A script's atmosphere over the app, in place of its pack's ([native]); the pack drew it at [rest] intensity. */
private class ScriptAtmosphere(
    private val native: AtmosphereRenderer?,
    private val recipe: DrawRecipe,
    private val knobs: Map<String, Float>,
    private val rest: Float,
) : AtmosphereRenderer {
    override val id: String get() = native?.id ?: "script"
    override val label: String get() = native?.label ?: "Script"
    override val params: List<ThemeParam> get() = native?.params.orEmpty()

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) = DrawRecipeCanvas(
        recipe,
        modifier,
        reducedMotion = isReducedMotion(),
        params = knobs,
        strength = if (rest > 0f) intensity / rest else 1f,
    )
}
