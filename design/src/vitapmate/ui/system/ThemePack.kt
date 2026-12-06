package vitapmate.ui.system

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.material3.ColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppPalette
import vitapmate.ui.ButtonSize
import vitapmate.ui.Feature

/** Semantic visual role of a container so each [SurfaceRenderer] applies the right material treatment. */
enum class SurfaceRole {
    Card,
    Panel,
    Tile,
    TilePrimary,
    Chip,
    Dialog,
    Sheet,
    Toast,
    TopBar,
    Input,
}

/** Semantic role for decorative badges, icon frames, hero emblems, and avatars. */
enum class BadgeRole {
    Hero,
    Status,
    Icon,
    Avatar,
    Watermark,
}

enum class ButtonKind { Primary, Tonal, Outline, Ghost, Danger }

enum class ActionPhase { Idle, Busy, Done }

enum class IconActionKind { Plain, Tonal, Outline, Filled }

enum class PreviewKind { Rounded, Glass, Pixel, Festive, Flat }

/** Declarative slider/knob exported by a [ThemePack] and rendered dynamically in Theme Studio. */
@Immutable
data class ThemeParam(
    val key: String,
    val label: String,
    val default: Float,
    val min: Float = 0f,
    val max: Float = 1f,
    val unit: String = "",
)

@Immutable
interface SurfaceRenderer {
    val id: String
    val label: String
    val needsBackdrop: Boolean get() = false
    val params: List<ThemeParam> get() = emptyList()

    @Composable
    fun Container(
        role: SurfaceRole,
        modifier: Modifier,
        shape: Shape,
        fill: Color,
        borderColor: Color?,
        onClick: (() -> Unit)?,
        padding: PaddingValues,
        content: @Composable BoxScope.() -> Unit,
    )

    /** Returns the theme-fitted shape for [role], letting packs override generic rounded corners. */
    @Composable
    fun containerShape(role: SurfaceRole, fallback: Shape): Shape = fallback

    /** Returns the theme-fitted silhouette for badges, icon frames, avatars, and watermarks. */
    @Composable
    fun badgeShape(role: BadgeRole, variant: Int = 0): Shape = LocalDesign.current.shapes.pill

    /** Renders a themed emblem/badge (Attendance %, Holiday hero, icon badge, avatar) with surface chrome. */
    @Composable
    fun Badge(
        role: BadgeRole,
        fill: Color,
        modifier: Modifier,
        variant: Int = 0,
        borderColor: Color? = null,
        content: @Composable BoxScope.() -> Unit,
    ) {
        DefaultBadge(badgeShape(role, variant), fill, modifier, borderColor, content)
    }

    /** Optional decorative chrome drawn along the top bar (e.g. pixel divider, frosted rim, festive garland). */
    @Composable
    fun TopBarDecoration(modifier: Modifier) {
        // Default: clean M3 top bar with no extra decoration.
    }
}

@Immutable
interface ControlRenderer {
    val id: String
    val label: String
    val needsBackdrop: Boolean get() = false
    val params: List<ThemeParam> get() = emptyList()

    @Composable
    fun Button(
        onPress: (() -> Unit)?,
        modifier: Modifier,
        kind: ButtonKind,
        size: ButtonSize,
        prefix: ImageVector?,
        content: @Composable RowScope.() -> Unit,
    )

    @Composable
    fun ActionButton(
        phase: ActionPhase,
        onPress: (() -> Unit)?,
        modifier: Modifier,
        size: ButtonSize,
        idleLabel: String,
        busyLabel: String,
        doneLabel: String,
        icon: ImageVector?,
    )

    @Composable
    fun IconAction(
        onPress: (() -> Unit)?,
        label: String,
        modifier: Modifier,
        kind: IconActionKind,
        content: @Composable () -> Unit,
    )

    @Composable
    fun ChoiceChip(
        selected: Boolean,
        onClick: () -> Unit,
        label: String,
        modifier: Modifier,
        icon: ImageVector?,
        enabled: Boolean,
    )

    @Composable
    fun Switch(
        checked: Boolean,
        onCheckedChange: ((Boolean) -> Unit)?,
        modifier: Modifier,
        enabled: Boolean,
    )

    @Composable
    fun Slider(
        value: Float,
        onValueChange: (Float) -> Unit,
        modifier: Modifier,
        valueRange: ClosedFloatingPointRange<Float>,
        enabled: Boolean,
        onValueChangeFinished: (() -> Unit)?,
    )

    @Composable
    fun SlideToConfirm(
        label: String,
        confirmedLabel: String,
        confirmed: Boolean,
        onConfirm: () -> Unit,
        modifier: Modifier,
        enabled: Boolean,
    )

    /** Renders a themed linear progress bar (standard progress bars & attendance bars with threshold). */
    @Composable
    fun ProgressTrack(
        progress: Float,
        color: Color,
        modifier: Modifier,
        height: Dp = 8.dp,
        trackColor: Color,
        haloColor: Color,
        threshold: Float? = null,
        marker: Float? = null,
    ) {
        DefaultProgressTrack(progress, color, modifier, height, trackColor, haloColor, threshold, marker)
    }

    /** Optional themed chrome container for segmented choice bars (`ConnectedChoice`). */
    @Composable
    fun SegmentedChrome(
        modifier: Modifier,
        content: @Composable BoxScope.() -> Unit,
    ) {
        DefaultSegmentedChrome(modifier, content)
    }

    /** Optional custom icon replacement for semantic feature/nav IDs (e.g. 8-bit pixel art icons). */
    fun iconOverride(featureId: String): ImageVector? = null

    /** Draws an icon with theme-specific visual effects (e.g. pixel drop-shadow, glass specular glow, gold sheen). */
    @Composable
    fun ThemedIcon(
        icon: ImageVector,
        contentDescription: String?,
        modifier: Modifier,
        tint: Color,
    ) {
        androidx.compose.material3.Icon(icon, contentDescription, modifier, tint = tint)
    }

    /** Draws the sliding active pill inside segmented bars (`ConnectedChoice`, `WeekStrip`). */
    @Composable
    fun SegmentedPill(
        modifier: Modifier,
        fill: Color,
        borderColor: Color? = null,
    ) {
        DefaultSegmentedPill(modifier, fill, borderColor)
    }
}

@Immutable
interface NavBarRenderer {
    val id: String
    val label: String
    val needsBackdrop: Boolean get() = false
    val params: List<ThemeParam> get() = emptyList()

    @Composable
    fun Draw(
        tabs: List<Feature>,
        position: () -> Float,
        modifier: Modifier,
        trackModifier: Modifier,
        lift: () -> Float,
        dragVelocity: () -> Float,
        filledIcon: (Feature) -> ImageVector,
        itemModifier: @Composable (index: Int, feature: Feature) -> Modifier,
    )
}

@Immutable
interface AtmosphereRenderer {
    val id: String
    val label: String
    val params: List<ThemeParam> get() = emptyList()

    @Composable
    fun Overlay(modifier: Modifier, intensity: Float)
}

@Immutable
data class ThemePalette(
    val id: String,
    val label: String,
    val primarySwatch: Color,
    val accentSwatch: Color,
    val surfaceSwatch: Color,
    val resolve: (dark: Boolean, pureBlack: Boolean) -> Pair<ColorScheme, AppPalette>,
)

@Immutable
data class DesignPreset(
    val id: String,
    val label: String,
    val tagline: String,
    val badge: String? = null,
    val config: DesignConfig,
    val previewPrimary: Color,
    val previewSurface: Color,
    val previewAccent: Color,
    val previewKind: PreviewKind = PreviewKind.Rounded,
)

/**
 * Plugin contract implemented by every `themes/<name>/` module.
 * Each pack may contribute any subset of presets, surfaces, controls, nav bars, atmospheres, and palettes.
 */
interface ThemePack {
    val id: String
    val preset: DesignPreset? get() = null
    val surfaces: List<SurfaceRenderer> get() = emptyList()
    val controls: List<ControlRenderer> get() = emptyList()
    val navBars: List<NavBarRenderer> get() = emptyList()
    val atmospheres: List<AtmosphereRenderer> get() = emptyList()
    val palettes: List<ThemePalette> get() = emptyList()
}

@Immutable
class ThemeRegistry(packs: List<ThemePack>) {
    val packs: List<ThemePack> = packs.distinctBy { it.id }
    val presets: List<DesignPreset> = this.packs.mapNotNull { it.preset }
    val surfaces: List<SurfaceRenderer> = this.packs.flatMap { it.surfaces }.distinctBy { it.id }
    val controls: List<ControlRenderer> = this.packs.flatMap { it.controls }.distinctBy { it.id }
    val navBars: List<NavBarRenderer> = this.packs.flatMap { it.navBars }.distinctBy { it.id }
    val atmospheres: List<AtmosphereRenderer> = this.packs.flatMap { it.atmospheres }.distinctBy { it.id }
    val palettes: List<ThemePalette> = this.packs.flatMap { it.palettes }.distinctBy { it.id }

    fun preset(id: String): DesignPreset = presets.firstOrNull { it.id == id } ?: presets.first()
    fun surface(id: String): SurfaceRenderer = surfaces.firstOrNull { it.id == id } ?: surfaces.first()
    fun controls(id: String): ControlRenderer = controls.firstOrNull { it.id == id } ?: controls.first()
    fun navBar(id: String): NavBarRenderer = navBars.firstOrNull { it.id == id } ?: navBars.first()
    fun atmosphere(id: String): AtmosphereRenderer? = atmospheres.firstOrNull { it.id == id }
    fun palette(id: String?): ThemePalette? = id?.let { key -> palettes.firstOrNull { it.id == key } }

    fun activeParams(config: DesignConfig): List<ThemeParam> = buildList {
        addAll(surface(config.surfaceId).params)
        addAll(controls(config.controlsId).params)
        addAll(navBar(config.navBarId).params)
        atmosphere(config.atmosphereId)?.let { addAll(it.params) }
    }.distinctBy { it.key }

    companion object {
        val Default: ThemeRegistry by lazy { ThemeRegistry(listOf(ExpressivePack, BuiltInExtrasPack)) }
    }
}

val LocalThemeRegistry = staticCompositionLocalOf { ThemeRegistry.Default }
