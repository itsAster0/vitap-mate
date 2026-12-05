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

val LocalSnackbar = staticCompositionLocalOf { SnackbarHostState() }

object AppTheme {
    val tones: Tones @Composable @ReadOnlyComposable get() = LocalPalette.current
    val palette: AppPalette @Composable @ReadOnlyComposable get() = LocalPalette.current
    val colors: AppColors @Composable @ReadOnlyComposable get() = LocalColors.current
    val type: AppType @Composable @ReadOnlyComposable get() = LocalType.current
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun AppTheme(dark: Boolean = isSystemInDarkTheme(), palette: Palette? = Palette.Default, pureBlack: Boolean = false, fontRes: Int = 0, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val wallpaper = palette == null && Build.VERSION.SDK_INT >= 31
    val chosen = palette ?: Palette.Default
    val scheme = when {
        wallpaper -> if (!dark) dynamicLightColorScheme(context)
        else dynamicDarkColorScheme(context).let { if (pureBlack) it.copy(background = Color.Black, surface = Color.Black, surfaceContainerLowest = Color.Black) else it }
        else -> remember(dark, chosen, pureBlack) { appColorScheme(dark, chosen, pureBlack) }
    }
    val font = rememberFont(fontRes)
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
