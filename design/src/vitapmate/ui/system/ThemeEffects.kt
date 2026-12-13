package vitapmate.ui.system

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.collectLatest
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin
import vitapmate.platform.nanoTime

/** Signature transition / easter-egg visual effects playable by any theme pack or studio action. */
enum class ThemeEffectKind {
    None,
    PrismSweep,
    PixelOneUp,
    NewYearFireworks,
    NotebookDoodle,
    GlyphPulse,
    CyberGlitch,
    SoftRipple,
}

data class ThemeBurst(
    val kind: ThemeEffectKind,
    val accent: Color? = null,
    val id: Long = nanoTime(),
)

/**
 * Lightweight, pointer-passthrough event bus for theme transitions and easter-egg celebrations.
 * Zero work at rest; animates once per trigger and respects [isReducedMotion].
 */
object ThemeEffects {
    internal val bursts = MutableSharedFlow<ThemeBurst>(
        extraBufferCapacity = 4,
        onBufferOverflow = BufferOverflow.DROP_OLDEST,
    )

    fun trigger(kind: ThemeEffectKind, accent: Color? = null) {
        if (kind != ThemeEffectKind.None) bursts.tryEmit(ThemeBurst(kind, accent))
    }

    fun triggerForConfig(config: DesignConfig, accent: Color? = null) {
        val kind = when {
            config.presetId == "liquid_glass" || config.surfaceId == "liquid_glass" || config.navBarId == "liquid_glass" ->
                ThemeEffectKind.PrismSweep
            config.presetId == "retro_pixel" || config.surfaceId == "retro_pixel" || config.navBarId == "pixel_dock" ->
                ThemeEffectKind.PixelOneUp
            config.presetId == "holiday" || config.surfaceId == "holiday_frost" || config.atmosphereId == "holiday_snow" ->
                ThemeEffectKind.NewYearFireworks
            config.presetId == "notebook" || config.surfaceId == "notebook_paper" || config.atmosphereId == "notebook_grid" ->
                ThemeEffectKind.NotebookDoodle
            config.presetId == "nothing" || config.surfaceId == "nothing_dot" || config.atmosphereId == "nothing_matrix" ->
                ThemeEffectKind.GlyphPulse
            config.presetId == "cyberpunk" || config.surfaceId == "cyber_hud" || config.atmosphereId == "cyber_grid" ->
                ThemeEffectKind.CyberGlitch
            else -> ThemeEffectKind.SoftRipple
        }
        trigger(kind, accent)
    }
}

private val SweepEase = CubicBezierEasing(0.22f, 1f, 0.36f, 1f)

@Composable
fun ThemeEffectsOverlay(modifier: Modifier = Modifier) {
    val reduced = isReducedMotion()
    var active by remember { mutableStateOf<ThemeBurst?>(null) }
    val progress = remember { Animatable(0f) }
    val scheme = MaterialTheme.colorScheme

    LaunchedEffect(reduced) {
        ThemeEffects.bursts.collectLatest { burst ->
            if (reduced) return@collectLatest
            active = burst
            progress.snapTo(0f)
            val duration = when (burst.kind) {
                ThemeEffectKind.PrismSweep -> 760
                ThemeEffectKind.PixelOneUp -> 920
                ThemeEffectKind.NewYearFireworks -> 1250
                ThemeEffectKind.NotebookDoodle -> 950
                ThemeEffectKind.GlyphPulse -> 860
                ThemeEffectKind.CyberGlitch -> 780
                ThemeEffectKind.SoftRipple -> 560
                ThemeEffectKind.None -> 0
            }
            if (duration > 0) {
                progress.animateTo(1f, tween(duration, easing = SweepEase))
            }
            active = null
        }
    }

    val burst = active ?: return
    val p = progress.value
    if (p <= 0f || p >= 1f) return
    val primary = burst.accent ?: scheme.primary
    val tertiary = scheme.tertiary

    Canvas(modifier.fillMaxSize()) {
        if (size.width <= 1f || size.height <= 1f) return@Canvas
        when (burst.kind) {
            ThemeEffectKind.PrismSweep -> drawPrismSweep(p, primary, tertiary)
            ThemeEffectKind.PixelOneUp -> drawPixelOneUp(p, primary, tertiary)
            ThemeEffectKind.NewYearFireworks -> drawNewYearFireworks(p, primary)
            ThemeEffectKind.NotebookDoodle -> drawNotebookDoodle(p, primary, tertiary)
            ThemeEffectKind.GlyphPulse -> drawGlyphPulse(p, primary)
            ThemeEffectKind.CyberGlitch -> drawCyberGlitch(p, primary, tertiary)
            ThemeEffectKind.SoftRipple -> drawSoftRipple(p, primary)
            ThemeEffectKind.None -> Unit
        }
    }
}

/** `sweepPage`-inspired iridescent refractive glass wave crossing the viewport. */
private fun DrawScope.drawPrismSweep(p: Float, primary: Color, tertiary: Color) {
    val fade = sin(p * PI.toFloat()).coerceIn(0f, 1f)
    val bandWidth = size.width * 0.42f
    val cx = -bandWidth + (size.width + bandWidth * 2f) * p
    val colors = listOf(
        Color.Transparent,
        Color(0xFF38BDF8).copy(alpha = 0.22f * fade),
        Color.White.copy(alpha = 0.38f * fade),
        primary.copy(alpha = 0.24f * fade),
        tertiary.copy(alpha = 0.18f * fade),
        Color.Transparent,
    )
    drawRect(
        brush = Brush.linearGradient(
            colors = colors,
            start = Offset(cx - bandWidth, 0f),
            end = Offset(cx + bandWidth, size.height * 0.35f),
        ),
    )
    // Specular caustic ribbon leading edge
    drawLine(
        color = Color.White.copy(alpha = 0.55f * fade),
        start = Offset(cx + bandWidth * 0.18f, 0f),
        end = Offset(cx - bandWidth * 0.18f, size.height),
        strokeWidth = 3.dp.toPx(),
    )
}

/** 8-bit CRT power-on horizontal scan beam + chunky stepped pixel confetti burst. */
private fun DrawScope.drawPixelOneUp(p: Float, primary: Color, tertiary: Color) {
    val px = 5.dp.toPx().roundToInt().toFloat().coerceAtLeast(4f)
    // Brief crisp CRT horizontal sweep line in first 45%
    if (p < 0.45f) {
        val beamP = p / 0.45f
        val beamY = (size.height * beamP / px).roundToInt() * px
        val beamAlpha = (1f - beamP) * 0.55f
        drawRect(
            color = primary.copy(alpha = beamAlpha),
            topLeft = Offset(0f, beamY),
            size = Size(size.width, px * 1.5f),
        )
    }
    // Chunky pixel burst from upper-center
    val originX = size.width * 0.5f
    val originY = size.height * 0.22f
    val palette = listOf(primary, tertiary, Color(0xFFF4B41B), Color(0xFF38B764), Color(0xFFD95763))
    val fade = (1f - ((p - 0.55f) / 0.45f).coerceIn(0f, 1f))
    for (i in 0 until 24) {
        val angle = (i / 24f) * (2f * PI.toFloat()) + (i % 3) * 0.17f
        val speed = (0.28f + (i % 5) * 0.13f) * size.width
        val dist = speed * p
        val gravity = size.height * 0.24f * p * p
        val rawX = originX + cos(angle) * dist
        val rawY = originY + sin(angle) * dist * 0.7f + gravity
        // Snap strictly to pixel grid
        val sx = (rawX / px).roundToInt() * px
        val sy = (rawY / px).roundToInt() * px
        val sq = if (i % 3 == 0) px * 2f else px
        drawRect(
            color = Color(0xFF1B1B26).copy(alpha = 0.45f * fade),
            topLeft = Offset(sx + px * 0.5f, sy + px * 0.5f),
            size = Size(sq, sq),
        )
        drawRect(
            color = palette[i % palette.size].copy(alpha = 0.92f * fade),
            topLeft = Offset(sx, sy),
            size = Size(sq, sq),
        )
    }
}

/** Dual champagne-gold & holly-crimson New Year firework starbursts + 4-point sparkles. */
private fun DrawScope.drawNewYearFireworks(p: Float, primary: Color) {
    val gold = Color(0xFFEAB308)
    val champagne = Color(0xFFFEF08A)
    val crimson = Color(0xFFDC2626)
    val bursts = listOf(
        Triple(Offset(size.width * 0.28f, size.height * 0.22f), gold, 0f),
        Triple(Offset(size.width * 0.74f, size.height * 0.18f), crimson, 0.14f),
        Triple(Offset(size.width * 0.52f, size.height * 0.30f), champagne, 0.28f),
    )
    bursts.forEachIndexed { bIdx, (center, color, delay) ->
        val local = ((p - delay) / (1f - delay)).coerceIn(0f, 1f)
        if (local <= 0f) return@forEachIndexed
        val fade = sin(local * PI.toFloat()).coerceIn(0f, 1f)
        val radius = size.width * (0.24f + bIdx * 0.04f) * local
        val rays = 14
        for (i in 0 until rays) {
            val angle = (i / rays.toFloat()) * (2f * PI.toFloat()) + bIdx * 0.4f
            val jitter = 0.75f + (i % 3) * 0.14f
            val r = radius * jitter
            val gravity = 28.dp.toPx() * local * local
            val tip = Offset(center.x + cos(angle) * r, center.y + sin(angle) * r + gravity)
            val tail = Offset(center.x + cos(angle) * (r * 0.62f), center.y + sin(angle) * (r * 0.62f) + gravity * 0.5f)
            val sparkColor = when {
                i % 3 == 0 -> champagne
                i % 2 == 0 -> color
                else -> if (bIdx == 1) gold else primary
            }
            drawLine(
                color = sparkColor.copy(alpha = 0.65f * fade),
                start = tail,
                end = tip,
                strokeWidth = 2.dp.toPx(),
            )
            // 4-point sparkle star at ray tip
            drawFourPointStar(tip, (4.5f * fade + 1.5f).dp.toPx(), sparkColor.copy(alpha = 0.92f * fade))
        }
        // Expanding golden halo ring
        drawCircle(
            color = gold.copy(alpha = 0.22f * fade),
            radius = radius * 0.9f,
            center = center,
            style = Stroke(width = 1.5.dp.toPx()),
        )
    }
}

private fun DrawScope.drawFourPointStar(center: Offset, radius: Float, color: Color) {
    if (radius <= 0.5f) return
    val inner = radius * 0.28f
    val path = Path().apply {
        moveTo(center.x, center.y - radius)
        lineTo(center.x + inner, center.y - inner)
        lineTo(center.x + radius, center.y)
        lineTo(center.x + inner, center.y + inner)
        lineTo(center.x, center.y + radius)
        lineTo(center.x - inner, center.y + inner)
        lineTo(center.x - radius, center.y)
        lineTo(center.x - inner, center.y - inner)
        close()
    }
    drawPath(path, color)
}

/** Highlighter marker swipe + sketchy notebook doodle stars & checkmarks. */
private fun DrawScope.drawNotebookDoodle(p: Float, primary: Color, tertiary: Color) {
    val fade = sin(p * PI.toFloat()).coerceIn(0f, 1f)
    val yellow = Color(0xFFFDE047)
    val coral = Color(0xFFFB7185)
    val mint = Color(0xFF34D399)
    // Diagonal marker swipe across upper third
    val swipeP = (p / 0.55f).coerceIn(0f, 1f)
    val startX = size.width * 0.08f
    val endX = startX + size.width * 0.84f * swipeP
    val y = size.height * 0.20f
    drawLine(
        color = yellow.copy(alpha = 0.34f * fade),
        start = Offset(startX, y + 6.dp.toPx()),
        end = Offset(endX, y - 4.dp.toPx()),
        strokeWidth = 22.dp.toPx(),
    )
    // Burst of hand-sketched stars and rings
    val origin = Offset(size.width * 0.5f, size.height * 0.22f)
    val inks = listOf(primary, tertiary, coral, mint, Color(0xFF1D4ED8))
    for (i in 0 until 14) {
        val angle = (i / 14f) * (2f * PI.toFloat()) + 0.2f
        val dist = size.width * (0.16f + (i % 4) * 0.08f) * p
        val pos = Offset(
            origin.x + cos(angle) * dist,
            origin.y + sin(angle) * dist * 0.68f + 18.dp.toPx() * p * p,
        )
        val col = inks[i % inks.size].copy(alpha = 0.85f * fade)
        val r = (6f + (i % 3) * 2.5f).dp.toPx()
        if (i % 2 == 0) {
            drawFourPointStar(pos, r, col)
        } else {
            drawCircle(color = col, radius = r * 0.6f, center = pos, style = Stroke(width = 2.dp.toPx()))
        }
    }
}

/** Nothing-style monochrome LED dot-matrix ripple rings + crimson center glyph pulse. */
private fun DrawScope.drawGlyphPulse(p: Float, primary: Color) {
    val fade = sin(p * PI.toFloat()).coerceIn(0f, 1f)
    val red = Color(0xFFD71921)
    val center = Offset(size.width * 0.5f, size.height * 0.36f)
    val maxR = size.width * 0.62f
    val step = 12.dp.toPx()
    // Expanding segmented LED dot rings
    for (ring in 0..2) {
        val ringP = ((p - ring * 0.14f) / 0.72f).coerceIn(0f, 1f)
        if (ringP <= 0f) continue
        val r = maxR * ringP
        val count = (24 + ring * 8)
        val ringFade = (1f - ringP) * fade
        for (i in 0 until count) {
            val a = (i / count.toFloat()) * (2f * PI.toFloat())
            val x = ((center.x + cos(a) * r) / step).roundToInt() * step
            val y = ((center.y + sin(a) * r) / step).roundToInt() * step
            val dotColor = if (ring == 0 && i % 4 == 0) red else primary
            drawCircle(
                color = dotColor.copy(alpha = 0.78f * ringFade),
                radius = (2.4f - ring * 0.3f).dp.toPx(),
                center = Offset(x, y),
            )
        }
    }
    // Signature crimson core dot
    drawCircle(
        color = red.copy(alpha = 0.90f * fade),
        radius = (5.dp.toPx() * (1f + 0.5f * sin(p * PI.toFloat()))),
        center = center,
    )
}

/** Cyberpunk cyan/magenta horizontal glitch slices + HUD scan beam. */
private fun DrawScope.drawCyberGlitch(p: Float, primary: Color, tertiary: Color) {
    val fade = sin(p * PI.toFloat()).coerceIn(0f, 1f)
    val cyan = Color(0xFF00F0FF)
    val magenta = Color(0xFFFF2A85)
    val beamY = size.height * p
    // Horizontal HUD scan beam with glow halo
    drawRect(
        brush = Brush.verticalGradient(
            colors = listOf(Color.Transparent, cyan.copy(alpha = 0.24f * fade), Color.Transparent),
            startY = beamY - 28.dp.toPx(),
            endY = beamY + 28.dp.toPx(),
        ),
        topLeft = Offset(0f, beamY - 28.dp.toPx()),
        size = Size(size.width, 56.dp.toPx()),
    )
    drawLine(
        color = cyan.copy(alpha = 0.85f * fade),
        start = Offset(0f, beamY),
        end = Offset(size.width, beamY),
        strokeWidth = 2.dp.toPx(),
    )
    // Staggered RGB-split glitch bars trailing the scanline
    val sliceCount = 7
    for (i in 0 until sliceCount) {
        val frac = ((i * 0.137f + p * 1.4f) % 1f)
        val y = size.height * frac
        val h = (2f + (i % 3) * 2.5f).dp.toPx()
        val w = size.width * (0.22f + (i % 4) * 0.14f)
        val x = ((i * 0.29f + p * 0.5f) % 0.7f) * size.width
        val col = when (i % 3) {
            0 -> cyan
            1 -> magenta
            else -> if (i % 2 == 0) primary else tertiary
        }
        drawRect(
            color = col.copy(alpha = 0.42f * fade),
            topLeft = Offset(x, y),
            size = Size(w, h),
        )
    }
}

private fun DrawScope.drawSoftRipple(p: Float, primary: Color) {
    val fade = (1f - p).coerceIn(0f, 1f)
    val radius = size.maxDimension * 0.72f * p
    drawCircle(
        color = primary.copy(alpha = 0.16f * fade),
        radius = radius,
        center = Offset(size.width * 0.5f, size.height * 0.35f),
        style = Stroke(width = (3.dp.toPx() * fade).coerceAtLeast(1f)),
    )
}
