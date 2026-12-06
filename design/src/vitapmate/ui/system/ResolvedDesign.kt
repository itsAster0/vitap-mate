package vitapmate.ui.system

import android.content.Context
import android.provider.Settings as AndroidSettings
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.Shapes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner

@Immutable
data class StyleShapes(
    val scale: Float = 1f,
) {
    private fun r(base: Float): Dp = (base * scale).coerceAtLeast(0f).dp
    private fun rounded(base: Float): Shape = if (scale <= 0.02f) RectangleShape else RoundedCornerShape(r(base))

    val bar: Shape = rounded(3f)
    val tight: Shape = rounded(4f)
    val extraSmall: Shape = rounded(6f)
    val small: Shape = rounded(8f)
    val chip: Shape = rounded(10f)
    val medium: Shape = rounded(12f)
    val tile: Shape = rounded(14f)
    val large: Shape = rounded(16f)
    val inset: Shape = rounded(18f)
    val largeIncreased: Shape = rounded(20f)
    val panel: Shape = rounded(22f)
    val extraLarge: Shape = rounded(24f)
    val card: Shape = rounded(26f)
    val extraLargeIncreased: Shape = rounded(28f)
    val dialog: Shape = rounded(32f)
    val pill: Shape = if (scale <= 0.02f) RectangleShape else CircleShape

    fun cornerRadius(baseDp: Dp): Dp = (baseDp.value * scale).coerceAtLeast(0f).dp

    fun toMaterialShapes(): Shapes = Shapes(
        extraSmall = if (scale <= 0.02f) RoundedCornerShape(0.dp) else RoundedCornerShape(r(6f)),
        small = if (scale <= 0.02f) RoundedCornerShape(0.dp) else RoundedCornerShape(r(8f)),
        medium = if (scale <= 0.02f) RoundedCornerShape(0.dp) else RoundedCornerShape(r(12f)),
        large = if (scale <= 0.02f) RoundedCornerShape(0.dp) else RoundedCornerShape(r(16f)),
        largeIncreased = if (scale <= 0.02f) RoundedCornerShape(0.dp) else RoundedCornerShape(r(20f)),
        extraLarge = if (scale <= 0.02f) RoundedCornerShape(0.dp) else RoundedCornerShape(r(24f)),
        extraLargeIncreased = if (scale <= 0.02f) RoundedCornerShape(0.dp) else RoundedCornerShape(r(28f)),
        extraExtraLarge = if (scale <= 0.02f) RoundedCornerShape(0.dp) else RoundedCornerShape(r(36f)),
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Immutable
class StyleMotion(val id: String) : MotionScheme {
    private val defaultSpatial: FiniteAnimationSpec<Any>
    private val fastSpatial: FiniteAnimationSpec<Any>
    private val slowSpatial: FiniteAnimationSpec<Any>
    private val defaultEffects: FiniteAnimationSpec<Any>
    private val fastEffects: FiniteAnimationSpec<Any>
    private val slowEffects: FiniteAnimationSpec<Any>

    init {
        when (id) {
            MOTION_FLUID -> {
                defaultSpatial = spring(dampingRatio = 0.72f, stiffness = 520f)
                fastSpatial = spring(dampingRatio = 0.74f, stiffness = 980f)
                slowSpatial = spring(dampingRatio = 0.76f, stiffness = 320f)
                defaultEffects = spring(dampingRatio = 0.95f, stiffness = 1800f)
                fastEffects = spring(dampingRatio = 1f, stiffness = 3200f)
                slowEffects = spring(dampingRatio = 0.95f, stiffness = 900f)
            }
            MOTION_SNAPPY -> {
                defaultSpatial = spring(dampingRatio = 0.96f, stiffness = 2400f)
                fastSpatial = spring(dampingRatio = 1f, stiffness = 4200f)
                slowSpatial = spring(dampingRatio = 0.95f, stiffness = 1400f)
                defaultEffects = tween(90)
                fastEffects = tween(50)
                slowEffects = tween(140)
            }
            MOTION_GENTLE -> {
                defaultSpatial = spring(dampingRatio = 0.84f, stiffness = 420f)
                fastSpatial = spring(dampingRatio = 0.86f, stiffness = 820f)
                slowSpatial = spring(dampingRatio = 0.88f, stiffness = 260f)
                defaultEffects = spring(dampingRatio = 1f, stiffness = 1400f)
                fastEffects = spring(dampingRatio = 1f, stiffness = 2400f)
                slowEffects = spring(dampingRatio = 1f, stiffness = 750f)
            }
            MOTION_REDUCED -> {
                defaultSpatial = tween(1)
                fastSpatial = tween(1)
                slowSpatial = tween(1)
                defaultEffects = tween(80)
                fastEffects = tween(50)
                slowEffects = tween(100)
            }
            else -> {
                defaultSpatial = spring(dampingRatio = 0.86f, stiffness = 1100f)
                fastSpatial = spring(dampingRatio = 0.85f, stiffness = 2000f)
                slowSpatial = spring(dampingRatio = 0.88f, stiffness = 650f)
                defaultEffects = spring(dampingRatio = 1f, stiffness = 3200f)
                fastEffects = spring(dampingRatio = 1f, stiffness = 5500f)
                slowEffects = spring(dampingRatio = 1f, stiffness = 1800f)
            }
        }
    }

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

@Immutable
data class ResolvedDesign(
    val config: DesignConfig,
    val registry: ThemeRegistry,
    val surface: SurfaceRenderer,
    val controls: ControlRenderer,
    val navBar: NavBarRenderer,
    val atmosphere: AtmosphereRenderer?,
    val shapes: StyleShapes,
    val motion: StyleMotion,
    val fontFamily: FontFamily,
) {
    val needsBackdrop: Boolean
        get() = surface.needsBackdrop || controls.needsBackdrop || navBar.needsBackdrop

    fun param(key: String, default: Float, min: Float = 0f, max: Float = 1f): Float =
        config.param(key, default, min, max)

    fun dp(base: Dp): Dp = (base.value * config.densityScale).dp
}

val LocalDesign = staticCompositionLocalOf {
    resolveDesign(DesignConfig.Default, ThemeRegistry.Default, FontFamily.Default)
}

fun resolveDesign(
    config: DesignConfig,
    registry: ThemeRegistry,
    baseSansFont: FontFamily,
): ResolvedDesign {
    val clean = config.normalized()
    val font = when (clean.fontId) {
        FONT_MONO -> FontFamily.Monospace
        FONT_SERIF -> FontFamily.Serif
        else -> baseSansFont
    }
    return ResolvedDesign(
        config = clean,
        registry = registry,
        surface = registry.surface(clean.surfaceId),
        controls = registry.controls(clean.controlsId),
        navBar = registry.navBar(clean.navBarId),
        atmosphere = if (clean.atmosphereId == ATMOSPHERE_NONE) null else registry.atmosphere(clean.atmosphereId),
        shapes = StyleShapes(clean.cornerScale),
        motion = StyleMotion(clean.motionId),
        fontFamily = font,
    )
}

/** True when Android animator duration scale is 0 or the user chose [MOTION_REDUCED]. */
@Composable
fun isReducedMotion(): Boolean {
    val design = LocalDesign.current
    if (design.config.motionId == MOTION_REDUCED) return true
    val context = LocalContext.current
    return remember(context) { animatorScale(context) == 0f }
}

private fun animatorScale(context: Context): Float = runCatching {
    AndroidSettings.Global.getFloat(context.contentResolver, AndroidSettings.Global.ANIMATOR_DURATION_SCALE, 1f)
}.getOrDefault(1f)

/**
 * Renders the active [AtmosphereRenderer] over the shell. Pointer-passthrough, pauses when the
 * lifecycle is not RESUMED, and hides automatically when reduced motion is active or intensity is 0.
 */
@Composable
fun AtmosphereHost(modifier: Modifier = Modifier) {
    val design = LocalDesign.current
    val atmosphere = design.atmosphere
    val intensity = design.config.atmosphereIntensity
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var active by remember(lifecycle) { mutableStateOf(lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) }
    DisposableEffect(lifecycle) {
        val obs = LifecycleEventObserver { _, _ ->
            active = lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
        }
        lifecycle.addObserver(obs)
        onDispose { lifecycle.removeObserver(obs) }
    }
    if (!active) return
    Box(modifier.fillMaxSize()) {
        if (atmosphere != null && intensity > 0.01f) {
            atmosphere.Overlay(Modifier.fillMaxSize(), intensity)
        }
        ThemeEffectsOverlay(Modifier.fillMaxSize())
    }
}
