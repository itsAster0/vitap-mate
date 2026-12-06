package vitapmate.themes.cyberpunk

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppPalette
import vitapmate.ui.ButtonSize
import vitapmate.ui.Feature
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
import vitapmate.ui.system.ResolvedDesign
import vitapmate.ui.system.SurfaceRenderer
import vitapmate.ui.system.SurfaceRole
import vitapmate.ui.system.ThemePack
import vitapmate.ui.system.ThemePalette
import vitapmate.ui.system.ThemeParam

// Ids are matched by `ThemeEffects.kt` (cyber glitch transition), so they must not change.
internal const val CYBERPUNK_ID = "cyberpunk"
internal const val CYBER_HUD_ID = "cyber_hud"
internal const val CYBER_NEON_ID = "cyber_neon"
internal const val CYBER_DECK_ID = "cyber_deck"
internal const val CYBER_GRID_ID = "cyber_grid"
internal const val NEON_NIGHT_ID = "neon_night"

internal const val PARAM_GLOW = "cyber.glow"
internal const val PARAM_BEVEL = "cyber.bevel"
internal const val PARAM_SCAN = "cyber.scan"
internal const val PARAM_CHROMA = "cyber.chroma"

internal const val DEFAULT_GLOW = 0.72f
internal const val DEFAULT_BEVEL = 0.65f
internal const val DEFAULT_SCAN = 0.55f
internal const val DEFAULT_CHROMA = 0.75f

internal val CyberParams = listOf(
    ThemeParam(key = PARAM_GLOW, label = "Neon glow", default = DEFAULT_GLOW, min = 0f, max = 1f),
    ThemeParam(key = PARAM_BEVEL, label = "Corner bevel", default = DEFAULT_BEVEL, min = 0f, max = 1f),
    ThemeParam(key = PARAM_SCAN, label = "HUD scanline", default = DEFAULT_SCAN, min = 0f, max = 1f),
    ThemeParam(key = PARAM_CHROMA, label = "Magenta accent", default = DEFAULT_CHROMA, min = 0f, max = 1f),
)

/**
 * Cyberpunk neon HUD theme pack: 45° chamfered telemetry frames with cyan/magenta corner ticks,
 * voltage-cell progress, circuit switches, a floating cyber-deck nav bar, a drifting HUD grid
 * atmosphere and the Neon Night palette (with a Daylight Chrome light mode).
 */
object CyberpunkPack : ThemePack {
    override val id = CYBERPUNK_ID

    override val preset = DesignPreset(
        id = CYBERPUNK_ID,
        label = "Cyberpunk",
        tagline = "Chamfered neon HUD, voltage bars & night-city glow",
        badge = "HUD",
        config = DesignConfig(
            presetId = CYBERPUNK_ID,
            surfaceId = CYBER_HUD_ID,
            controlsId = CYBER_NEON_ID,
            navBarId = CYBER_DECK_ID,
            atmosphereId = CYBER_GRID_ID,
            paletteId = NEON_NIGHT_ID,
            fontId = FONT_MONO,
            motionId = MOTION_SNAPPY,
            cornerScale = 0f,
            borderScale = 1f,
            shadowScale = 0.6f,
            atmosphereIntensity = 0.6f,
            params = mapOf(
                PARAM_GLOW to DEFAULT_GLOW,
                PARAM_BEVEL to DEFAULT_BEVEL,
                PARAM_SCAN to DEFAULT_SCAN,
                PARAM_CHROMA to DEFAULT_CHROMA,
            ),
        ),
        previewPrimary = Color(0xFF00F0FF),
        previewSurface = Color(0xFF0F1426),
        previewAccent = Color(0xFFFF2A85),
        previewKind = PreviewKind.Flat,
    )

    override val surfaces = listOf(CyberHudSurfaceRenderer)
    override val controls = listOf(CyberNeonControlRenderer)
    override val navBars = listOf(CyberDeckNavBarRenderer)
    override val atmospheres = listOf(CyberGridAtmosphere)
    override val palettes = listOf(NeonNightPalette)
}

// region Tokens

/** Live values of the four Theme Studio knobs plus the global border scale. */
@Immutable
internal data class CyberTuning(
    val glow: Float,
    val bevel: Float,
    val scan: Float,
    val chroma: Float,
    val border: Float,
) {
    /** Corner cut for a frame whose default-bevel cut is roughly [base] dp. */
    fun cut(base: Float): Dp = (base * bevel * 1.5f).coerceIn(0f, base * 1.5f).dp

    fun rim(base: Float = 1f): Dp = (base * border).coerceIn(0f, 3f).dp
}

internal fun ResolvedDesign.cyberTuning(): CyberTuning = CyberTuning(
    glow = param(PARAM_GLOW, DEFAULT_GLOW),
    bevel = param(PARAM_BEVEL, DEFAULT_BEVEL),
    scan = param(PARAM_SCAN, DEFAULT_SCAN),
    chroma = param(PARAM_CHROMA, DEFAULT_CHROMA),
    border = config.borderScale,
)

/** Octagon cut as a fraction of the badge's short side; 0 bevel gives a square readout. */
internal fun octFraction(bevel: Float): Float = (0.3f * bevel / DEFAULT_BEVEL).coerceIn(0f, 0.34f)

/** Neon roles read from the active scheme so mixed palettes still get matching HUD chrome. */
@Immutable
internal data class CyberInk(
    val dark: Boolean,
    val cyan: Color,
    val magenta: Color,
    val volt: Color,
    val line: Color,
) {
    /** Neon halos read as mud on light backgrounds, so daylight mode keeps them at half strength. */
    fun glow(t: CyberTuning): Float = t.glow * if (dark) 1f else 0.5f

    fun cyanTick(t: CyberTuning): Color = cyan.copy(alpha = (0.55f + 0.45f * t.glow).coerceIn(0f, 1f))

    fun magentaTick(t: CyberTuning): Color = magenta.copy(alpha = (t.chroma * if (dark) 0.95f else 0.85f).coerceIn(0f, 1f))

    fun sheen(t: CyberTuning): Color = cyan.copy(alpha = (if (dark) 0.07f else 0.04f) * (0.4f + 0.6f * t.glow))

    /** Brighter (dark) or deeper (light) rim for a solid neon fill. */
    fun edge(c: Color): Color = lerp(c, if (dark) Color.White else Color.Black, if (dark) 0.45f else 0.25f)
}

@Composable
@ReadOnlyComposable
internal fun cyberInk(): CyberInk {
    val s = MaterialTheme.colorScheme
    return CyberInk(
        dark = s.surface.luminance() < 0.5f,
        cyan = s.primary,
        magenta = s.tertiary,
        volt = s.secondary,
        line = s.outlineVariant,
    )
}

// endregion

// region Palette

private val NeonNightPalette = ThemePalette(
    id = NEON_NIGHT_ID,
    label = "Neon Night",
    primarySwatch = Color(0xFF00F0FF),
    accentSwatch = Color(0xFFFF2A85),
    surfaceSwatch = Color(0xFF0F1426),
    resolve = ::resolveNeonNight,
)

private fun resolveNeonNight(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val scheme = if (dark) neonNightDark(pureBlack) else daylightChrome()
    val accent = Tone(
        base = scheme.primary,
        subtle = if (dark) Color(0xFF0A2A33) else Color(0xFFDDF2FC),
        onSubtle = scheme.onPrimaryContainer,
    )
    return scheme to AppPalette.fromSeed(scheme, dark, accent, scheme.primary)
}

private fun neonNightDark(pureBlack: Boolean): ColorScheme {
    val bg = if (pureBlack) Color.Black else Color(0xFF070913)
    val lowest = if (pureBlack) Color.Black else Color(0xFF05070F)
    val low = if (pureBlack) Color(0xFF0E1424) else Color(0xFF101629)
    val mid = if (pureBlack) Color(0xFF131B30) else Color(0xFF151D34)
    val high = if (pureBlack) Color(0xFF19243E) else Color(0xFF1B2540)
    val highest = if (pureBlack) Color(0xFF212E4F) else Color(0xFF233050)
    return darkColorScheme(
        primary = Color(0xFF00F0FF),
        onPrimary = Color(0xFF04121A),
        primaryContainer = Color(0xFF003A44),
        onPrimaryContainer = Color(0xFFB8FBFF),
        inversePrimary = Color(0xFF0077B6),
        secondary = Color(0xFFFFE600),
        onSecondary = Color(0xFF1F1A00),
        secondaryContainer = Color(0xFF1F2A48),
        onSecondaryContainer = Color(0xFFFFF07A),
        tertiary = Color(0xFFFF2A85),
        onTertiary = Color(0xFF2B0014),
        tertiaryContainer = Color(0xFF5C0A33),
        onTertiaryContainer = Color(0xFFFFD1E4),
        background = bg,
        onBackground = Color(0xFFEEF6FF),
        surface = bg,
        onSurface = Color(0xFFEEF6FF),
        surfaceVariant = Color(0xFF1B2440),
        onSurfaceVariant = Color(0xFF8FA8C8),
        surfaceTint = Color(0xFF00F0FF),
        inverseSurface = Color(0xFFEEF6FF),
        inverseOnSurface = Color(0xFF0F1426),
        error = Color(0xFFFF4D5E),
        onError = Color(0xFF2D0007),
        errorContainer = Color(0xFF5E0C18),
        onErrorContainer = Color(0xFFFFDADB),
        outline = Color(0xFF3E5378),
        outlineVariant = Color(0xFF222E4C),
        scrim = Color.Black,
        surfaceBright = Color(0xFF26314F),
        surfaceDim = lowest,
        surfaceContainerLowest = lowest,
        surfaceContainerLow = low,
        surfaceContainer = mid,
        surfaceContainerHigh = high,
        surfaceContainerHighest = highest,
    )
}

private fun daylightChrome(): ColorScheme = lightColorScheme(
    primary = Color(0xFF0070B8),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFC9EAFC),
    onPrimaryContainer = Color(0xFF002F4D),
    inversePrimary = Color(0xFF5FDFFF),
    secondary = Color(0xFFC77D00),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFD8E9F7),
    onSecondaryContainer = Color(0xFF00416B),
    tertiary = Color(0xFFE11D62),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFFFD9E6),
    onTertiaryContainer = Color(0xFF5C0026),
    background = Color(0xFFE5EEF6),
    onBackground = Color(0xFF0B1324),
    surface = Color(0xFFE5EEF6),
    onSurface = Color(0xFF0B1324),
    surfaceVariant = Color(0xFFD6E2EE),
    onSurfaceVariant = Color(0xFF42526B),
    surfaceTint = Color(0xFF0070B8),
    inverseSurface = Color(0xFF1A2236),
    inverseOnSurface = Color(0xFFEDF2F8),
    error = Color(0xFFC4162F),
    onError = Color(0xFFFFFFFF),
    errorContainer = Color(0xFFFFDADB),
    onErrorContainer = Color(0xFF410008),
    outline = Color(0xFF667894),
    outlineVariant = Color(0xFFB0C2D8),
    scrim = Color(0xFF0B1324),
    surfaceBright = Color(0xFFFFFFFF),
    surfaceDim = Color(0xFFCCD9E6),
    surfaceContainerLowest = Color(0xFFFAFDFF),
    surfaceContainerLow = Color(0xFFF2F7FC),
    surfaceContainer = Color(0xFFEAF2FA),
    surfaceContainerHigh = Color(0xFFDEE9F4),
    surfaceContainerHighest = Color(0xFFD2E0EE),
)

// endregion

// region Renderers

object CyberHudSurfaceRenderer : SurfaceRenderer {
    override val id = CYBER_HUD_ID
    override val label = "Cyber HUD"
    override val params = CyberParams

    @Composable
    override fun containerShape(role: SurfaceRole, fallback: Shape): Shape {
        val t = LocalDesign.current.cyberTuning()
        val chrome = roleChrome(role)
        val cut = t.cut(chrome.cut)
        return remember(cut, chrome.asymmetric) { CyberChamferShape(cut, chrome.asymmetric) }
    }

    @Composable
    override fun badgeShape(role: BadgeRole, variant: Int): Shape {
        val t = LocalDesign.current.cyberTuning()
        return remember(role, t.bevel) { cyberBadgeShape(role, t) }
    }

    @Composable
    override fun Badge(
        role: BadgeRole,
        fill: Color,
        modifier: Modifier,
        variant: Int,
        borderColor: Color?,
        content: @Composable BoxScope.() -> Unit,
    ) = CyberBadge(role, fill, modifier, borderColor, content)

    @Composable
    override fun TopBarDecoration(modifier: Modifier) = CyberTopBarRule(modifier)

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
    ) = CyberContainer(role, modifier, fill, borderColor, onClick, padding, content)
}

object CyberNeonControlRenderer : ControlRenderer {
    override val id = CYBER_NEON_ID
    override val label = "Neon Circuit"
    override val params = CyberParams

    @Composable
    override fun Button(
        onPress: (() -> Unit)?,
        modifier: Modifier,
        kind: ButtonKind,
        size: ButtonSize,
        prefix: ImageVector?,
        content: @Composable RowScope.() -> Unit,
    ) = CyberButton(onPress, modifier, kind, size, prefix, content)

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
    ) = CyberActionButton(phase, onPress, modifier, size, idleLabel, busyLabel, doneLabel, icon)

    @Composable
    override fun IconAction(
        onPress: (() -> Unit)?,
        label: String,
        modifier: Modifier,
        kind: IconActionKind,
        content: @Composable () -> Unit,
    ) = CyberIconAction(onPress, label, modifier, kind, content)

    @Composable
    override fun ChoiceChip(
        selected: Boolean,
        onClick: () -> Unit,
        label: String,
        modifier: Modifier,
        icon: ImageVector?,
        enabled: Boolean,
    ) = CyberChoiceChip(selected, onClick, label, modifier, icon, enabled)

    @Composable
    override fun Switch(
        checked: Boolean,
        onCheckedChange: ((Boolean) -> Unit)?,
        modifier: Modifier,
        enabled: Boolean,
    ) = CyberSwitch(checked, onCheckedChange, modifier, enabled)

    @Composable
    override fun Slider(
        value: Float,
        onValueChange: (Float) -> Unit,
        modifier: Modifier,
        valueRange: ClosedFloatingPointRange<Float>,
        enabled: Boolean,
        onValueChangeFinished: (() -> Unit)?,
    ) = CyberSlider(value, onValueChange, modifier, valueRange, enabled, onValueChangeFinished)

    @Composable
    override fun SlideToConfirm(
        label: String,
        confirmedLabel: String,
        confirmed: Boolean,
        onConfirm: () -> Unit,
        modifier: Modifier,
        enabled: Boolean,
    ) = CyberSlideToConfirm(label, confirmedLabel, confirmed, onConfirm, modifier, enabled)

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
    ) = CyberProgressTrack(progress, color, modifier, height, trackColor, haloColor, threshold, marker)

    @Composable
    override fun SegmentedChrome(
        modifier: Modifier,
        content: @Composable BoxScope.() -> Unit,
    ) = CyberSegmentedChrome(modifier, content)

    @Composable
    override fun SegmentedPill(
        modifier: Modifier,
        fill: Color,
        borderColor: Color?,
    ) = CyberSegmentedPill(modifier, fill, borderColor)

    override fun iconOverride(featureId: String): ImageVector? = CyberpunkIcons.forId(featureId)

    @Composable
    override fun ThemedIcon(
        icon: ImageVector,
        contentDescription: String?,
        modifier: Modifier,
        tint: Color,
    ) = CyberGlowIcon(icon, contentDescription, modifier, tint)
}

object CyberDeckNavBarRenderer : NavBarRenderer {
    override val id = CYBER_DECK_ID
    override val label = "Cyber Deck"
    override val params = CyberParams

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
    ) = CyberDeckNavBar(tabs, position, modifier, trackModifier, lift, dragVelocity, filledIcon, itemModifier)
}

// endregion
