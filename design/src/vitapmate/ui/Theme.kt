package vitapmate.ui

import android.os.Build
import androidx.compose.animation.core.*
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.LocalThemeRegistry
import vitapmate.ui.system.ResolvedDesign
import vitapmate.ui.system.StyleShapes
import vitapmate.ui.system.ThemeRegistry
import vitapmate.ui.system.resolveDesign
import vitapmate.ui.system.seededColorScheme

object Space {
    val xs = 4.dp
    val sm = 8.dp
    val md = 12.dp
    val lg = 16.dp
    val xl = 24.dp
    val xxl = 32.dp
    val page = 16.dp
}

object Radii {
    val sm = 8.dp
    val md = 12.dp
    val lg = 16.dp
    val xl = 24.dp
    val pill = 999.dp
}

object Corners {
    val bar = RoundedCornerShape(3.dp)
    val tight = RoundedCornerShape(4.dp)
    val chip = RoundedCornerShape(10.dp)
    val tile = RoundedCornerShape(14.dp)
    val inset = RoundedCornerShape(18.dp)
    val panel = RoundedCornerShape(22.dp)
    val card = RoundedCornerShape(26.dp)
}

object Motion {
    const val MEDIUM = 140
    const val SLOW = 220

    const val DRAW = 600

    const val LINGER = 900

    const val PULSE = 1600
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
object AppMotionScheme : MotionScheme {
    private val defaultSpatial = spring<Any>(dampingRatio = 0.86f, stiffness = 1100f)
    private val fastSpatial = spring<Any>(dampingRatio = 0.85f, stiffness = 2000f)
    private val slowSpatial = spring<Any>(dampingRatio = 0.88f, stiffness = 650f)
    private val defaultEffects = spring<Any>(dampingRatio = 1f, stiffness = 3200f)
    private val fastEffects = spring<Any>(dampingRatio = 1f, stiffness = 5500f)
    private val slowEffects = spring<Any>(dampingRatio = 1f, stiffness = 1800f)

    @Suppress("UNCHECKED_CAST")
    override fun <T> defaultSpatialSpec(): FiniteAnimationSpec<T> = defaultSpatial as FiniteAnimationSpec<T>

    @Suppress("UNCHECKED_CAST")
    override fun <T> fastSpatialSpec(): FiniteAnimationSpec<T> = fastSpatial as FiniteAnimationSpec<T>

    @Suppress("UNCHECKED_CAST")
    override fun <T> slowSpatialSpec(): FiniteAnimationSpec<T> = slowSpatial as FiniteAnimationSpec<T>

    @Suppress("UNCHECKED_CAST")
    override fun <T> defaultEffectsSpec(): FiniteAnimationSpec<T> = defaultEffects as FiniteAnimationSpec<T>

    @Suppress("UNCHECKED_CAST")
    override fun <T> fastEffectsSpec(): FiniteAnimationSpec<T> = fastEffects as FiniteAnimationSpec<T>

    @Suppress("UNCHECKED_CAST")
    override fun <T> slowEffectsSpec(): FiniteAnimationSpec<T> = slowEffects as FiniteAnimationSpec<T>
}

private val LocalColors = staticCompositionLocalOf { AppColors.of(appColorScheme(false), false) }
private val LocalPalette = staticCompositionLocalOf { AppPalette.of(appColorScheme(false), false) }
private val LocalType = staticCompositionLocalOf { AppType() }

val LocalSnackbar = staticCompositionLocalOf { SnackbarHostState() }

object AppTheme {
    val tones: Tones @Composable @ReadOnlyComposable get() = LocalPalette.current
    val palette: AppPalette @Composable @ReadOnlyComposable get() = LocalPalette.current
    val colors: AppColors @Composable @ReadOnlyComposable get() = LocalColors.current
    val type: AppType @Composable @ReadOnlyComposable get() = LocalType.current
    val design: ResolvedDesign @Composable @ReadOnlyComposable get() = LocalDesign.current
    val shapes: StyleShapes @Composable @ReadOnlyComposable get() = LocalDesign.current.shapes
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AppTheme(
    dark: Boolean = isSystemInDarkTheme(),
    palette: Palette? = Palette.Default,
    pureBlack: Boolean = false,
    fontRes: Int = 0,
    designConfig: DesignConfig = DesignConfig.Default,
    registry: ThemeRegistry = ThemeRegistry.Default,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val baseFont = rememberFont(fontRes)
    val resolved = remember(designConfig, registry, baseFont) { resolveDesign(designConfig, registry, baseFont) }
    val clean = resolved.config
    val customSeed = clean.customSeedArgb?.let(::Color)
    val themePalette = remember(clean.paletteId, registry) { registry.palette(clean.paletteId) }

    val wallpaper = customSeed == null && themePalette == null && palette == null && Build.VERSION.SDK_INT >= 31
    val chosen = palette ?: Palette.Default

    val (scheme, appPalette) = remember(dark, chosen, pureBlack, wallpaper, customSeed, themePalette) {
        when {
            customSeed != null -> seededColorScheme(customSeed, dark, pureBlack)
            themePalette != null -> themePalette.resolve(dark, pureBlack)
            wallpaper -> {
                val s = if (!dark) dynamicLightColorScheme(context)
                else dynamicDarkColorScheme(context).let { if (pureBlack) it.copy(background = Color.Black, surface = Color.Black, surfaceContainerLowest = Color.Black) else it }
                s to AppPalette.wallpaper(s, dark, context)
            }
            else -> {
                val s = appColorScheme(dark, chosen, pureBlack)
                s to AppPalette.of(s, dark, chosen)
            }
        }
    }

    val type = remember(resolved.fontFamily) { AppType(resolved.fontFamily) }
    val typography = remember(resolved.fontFamily) { appTypography(resolved.fontFamily) }
    val shapes = remember(resolved.shapes) { resolved.shapes.toMaterialShapes() }
    val snackbar = remember { SnackbarHostState() }
    MaterialExpressiveTheme(scheme, resolved.motion, shapes, typography) {
        CompositionLocalProvider(
            LocalThemeRegistry provides registry,
            LocalDesign provides resolved,
            LocalColors provides remember(scheme, dark) { AppColors.of(scheme, dark) },
            LocalPalette provides appPalette,
            LocalType provides type,
            LocalSnackbar provides snackbar,
            LocalContentColor provides scheme.onBackground,
            LocalTextStyle provides MaterialTheme.typography.bodyLarge,
            content = content,
        )
    }
}
