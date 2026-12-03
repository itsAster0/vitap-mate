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

/** Spacing scale (4pt grid). */
object Space {
    val xs = 4.dp
    val sm = 8.dp
    val md = 12.dp
    val lg = 16.dp
    val xl = 24.dp
    val xxl = 32.dp
    /** Horizontal inset for page content inside the shell. */
    val page = 16.dp
}

/** Corner radii used across surfaces; the M3 shape scale is built from them. */
object Radii {
    val sm = 8.dp
    val md = 12.dp
    val lg = 16.dp
    val xl = 24.dp
    val pill = 999.dp
}

/**
 * Corners screens repeat between the M3 steps (`MaterialTheme.shapes`: 6, 8, 12, 16, 20, 24, 28,
 * 36 dp); a radius on that scale uses the M3 shape instead.
 */
object Corners {
    /** 3 dp: bars, ticks and legend swatches. */
    val bar = RoundedCornerShape(3.dp)
    /** 4 dp: nearly square (a page, a failed run). */
    val tight = RoundedCornerShape(4.dp)
    /** 10 dp: small chips and grid cells. */
    val chip = RoundedCornerShape(10.dp)
    /** 14 dp: icon tiles, badges and notes inside a card. */
    val tile = RoundedCornerShape(14.dp)
    /** 18 dp: blocks inset in a card or sheet. */
    val inset = RoundedCornerShape(18.dp)
    /** 22 dp: Wrapped's slide panels. */
    val panel = RoundedCornerShape(22.dp)
    /** 26 dp: large cards (a document, the calculator). */
    val card = RoundedCornerShape(26.dp)
}

/** Motion durations in ms for hand-written tweens; M3 components use [AppMotionScheme]. */
object Motion {
    const val FAST = 80
    const val MEDIUM = 140
    const val SLOW = 220

    /** A path drawing itself in (a chart's line, a check): long enough to follow, once. */
    const val DRAW = 600

    /** How long "this just changed" stays visible as it fades. */
    const val LINGER = 900

    /** One beat of a repeating "live" ping. */
    const val PULSE = 1600
}

/**
 * Snappy expressive motion scheme: keeps M3 Expressive's spring feel with higher stiffness and
 * tighter damping so transitions, sheets, cards and controls feel fluid and immediate.
 */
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

private val AppShapes = Shapes(
    extraSmall = RoundedCornerShape(6.dp),
    small = RoundedCornerShape(Radii.sm),
    medium = RoundedCornerShape(Radii.md),
    large = RoundedCornerShape(Radii.lg),
    largeIncreased = RoundedCornerShape(20.dp),
    extraLarge = RoundedCornerShape(Radii.xl),
    extraLargeIncreased = RoundedCornerShape(28.dp),
    extraExtraLarge = RoundedCornerShape(36.dp),
)

private val LocalColors = staticCompositionLocalOf { AppColors.of(appColorScheme(false), false) }
private val LocalPalette = staticCompositionLocalOf { AppPalette.of(appColorScheme(false), false) }
private val LocalType = staticCompositionLocalOf { AppType() }

/** The app-wide snackbar queue (see [ToastHost]); screens may show their own snackbars on it. */
val LocalSnackbar = staticCompositionLocalOf { SnackbarHostState() }

object AppTheme {
    /** Status tones (success, warning, danger, lab, accent) on top of the M3 scheme. */
    val tones: Tones @Composable @ReadOnlyComposable get() = LocalPalette.current
    /** Older name for [tones]. */
    val palette: AppPalette @Composable @ReadOnlyComposable get() = LocalPalette.current
    /** forui's neutral roles, derived from the M3 scheme (older components). */
    val colors: AppColors @Composable @ReadOnlyComposable get() = LocalColors.current
    /** forui's sizes (older components); new code uses `MaterialTheme.typography`. */
    val type: AppType @Composable @ReadOnlyComposable get() = LocalType.current
}

/**
 * Material 3 Expressive with Google Sans Flex and [palette]'s colours; null [palette] takes the wallpaper's
 * (Android 12+, else the default palette). Status tones lean toward the accent. [pureBlack]
 * makes dark surfaces black (OLED).
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AppTheme(dark: Boolean = isSystemInDarkTheme(), palette: Palette? = Palette.Default, pureBlack: Boolean = false, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val wallpaper = palette == null && Build.VERSION.SDK_INT >= 31
    val chosen = palette ?: Palette.Default
    val scheme = when {
        wallpaper -> if (!dark) dynamicLightColorScheme(context)
        else dynamicDarkColorScheme(context).let { if (pureBlack) it.copy(background = Color.Black, surface = Color.Black, surfaceContainerLowest = Color.Black) else it }
        else -> remember(dark, chosen, pureBlack) { appColorScheme(dark, chosen, pureBlack) }
    }
    val font = rememberFont()
    val type = remember(font) { AppType(font) }
    val typography = remember(font) { appTypography(font) }
    val snackbar = remember { SnackbarHostState() }
    MaterialExpressiveTheme(scheme, AppMotionScheme, AppShapes, typography) {
        CompositionLocalProvider(
            LocalColors provides remember(scheme, dark) { AppColors.of(scheme, dark) },
            LocalPalette provides remember(scheme, dark, chosen, wallpaper) { if (wallpaper) AppPalette.wallpaper(scheme, dark, context) else AppPalette.of(scheme, dark, chosen) },
            LocalType provides type,
            LocalSnackbar provides snackbar,
            LocalContentColor provides scheme.onBackground,
            LocalTextStyle provides MaterialTheme.typography.bodyLarge,
            content = content,
        )
    }
}
