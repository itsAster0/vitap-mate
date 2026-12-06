package vitapmate.themes.holiday

import androidx.compose.foundation.Canvas
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.AtmosphereRenderer
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.isReducedMotion
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

private data class SnowFlake(
    val xFrac: Float,
    val yFrac: Float,
    val radiusDp: Float,
    val fallSpeed: Float,
    val swayAmpDp: Float,
    val swayFreq: Float,
    val phase: Float,
    val alpha: Float,
    val depth: Int,
)

private data class GoldSparkle(
    val xFrac: Float,
    val yFrac: Float,
    val armDp: Float,
    val twinkleFreq: Float,
    val phase: Float,
    val alpha: Float,
    val warmShift: Float,
)

private const val MAX_FLAKES = 72
private const val MAX_SPARKLES = 22
private const val TWO_PI = (2.0 * PI).toFloat()

// Precomputed deterministic multi-depth flake field (0 = far, 1 = mid, 2 = near) for zero per-frame allocations.
private val SNOW_FIELD: List<SnowFlake> = List(MAX_FLAKES) { i ->
    val depth = when {
        i % 7 == 0 -> 2
        i % 3 == 0 -> 1
        else -> 0
    }
    val h1 = ((i * 73 + 19) % 101) / 101f
    val h2 = ((i * 41 + 29) % 97) / 97f
    val h3 = ((i * 59 + 13) % 89) / 89f
    val radius = when (depth) {
        2 -> 2.7f + h3 * 1.4f
        1 -> 1.7f + h3 * 0.9f
        else -> 1.0f + h3 * 0.65f
    }
    val speed = when (depth) {
        2 -> 0.095f + h2 * 0.045f
        1 -> 0.058f + h2 * 0.032f
        else -> 0.032f + h2 * 0.022f
    }
    val swayAmp = when (depth) {
        2 -> 18f + h1 * 14f
        1 -> 11f + h1 * 10f
        else -> 6f + h1 * 6f
    }
    val alpha = when (depth) {
        2 -> 0.56f + h3 * 0.24f
        1 -> 0.36f + h3 * 0.22f
        else -> 0.20f + h3 * 0.16f
    }
    SnowFlake(
        xFrac = h1,
        yFrac = h2,
        radiusDp = radius,
        fallSpeed = speed,
        swayAmpDp = swayAmp,
        swayFreq = 0.45f + h3 * 0.65f,
        phase = h1 * TWO_PI + h2 * 3.1f,
        alpha = alpha,
        depth = depth,
    )
}

// Precomputed deterministic field of celebratory 4-point New Year champagne-gold sparkles.
private val SPARKLE_FIELD: List<GoldSparkle> = List(MAX_SPARKLES) { i ->
    val h1 = ((i * 67 + 23) % 97) / 97f
    val h2 = ((i * 53 + 11) % 89) / 89f
    val h3 = ((i * 37 + 17) % 83) / 83f
    GoldSparkle(
        xFrac = 0.05f + h1 * 0.90f,
        yFrac = 0.04f + h2 * 0.86f,
        armDp = 3.6f + h3 * 3.4f,
        twinkleFreq = 0.34f + h3 * 0.52f,
        phase = h1 * TWO_PI + h2 * 4.3f,
        alpha = 0.34f + h3 * 0.36f,
        warmShift = h2,
    )
}

/**
 * Holiday winter atmosphere pairing gentle multi-depth Christmas snowfall (near flakes as turning
 * six-arm crystals, frost-rimmed in light mode) with twinkling 4-point New Year champagne-gold starbursts.
 * Renders serene static snow and stars when reduced motion is enabled and intercepts zero pointer events.
 */
object HolidayAtmosphere : AtmosphereRenderer {
    override val id = HOLIDAY_SNOW_ATMOSPHERE_ID
    override val label = "Snow & Sparkle"
    override val params = listOf(ParamSnow, ParamWind, ParamSparkle)

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) {
        val design = LocalDesign.current
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.surface.luminance() < 0.5f
        val reduced = isReducedMotion()

        val snowDensity = design.param(PARAM_SNOW, 0.65f)
        val windStrength = design.param(PARAM_WIND, 0.45f)
        val sparkleAmount = design.param(PARAM_SPARKLE, 0.6f)
        val frostSheen = design.param(PARAM_FROST, 0.65f)
        val goldLevel = design.param(PARAM_GOLD, 0.75f)
        val clampedIntensity = intensity.coerceIn(0f, 1f)
        val flakeCount = (MAX_FLAKES * snowDensity * clampedIntensity).roundToInt().coerceIn(0, MAX_FLAKES)
        val sparkleCount = (MAX_SPARKLES * sparkleAmount * clampedIntensity).roundToInt().coerceIn(0, MAX_SPARKLES)

        var elapsedSec by remember { mutableFloatStateOf(0f) }
        LaunchedEffect(reduced) {
            if (reduced) return@LaunchedEffect
            var lastNs = 0L
            while (true) {
                withFrameNanos { now ->
                    if (lastNs != 0L) {
                        val dt = ((now - lastNs) / 1_000_000_000f).coerceIn(0f, 0.05f)
                        elapsedSec = (elapsedSec + dt) % 3600f
                    }
                    lastNs = now
                }
            }
        }

        val frostTopColor = if (dark) Color(0xFFD8F3FF) else Color(0xFFB7DDF0)
        val flakeCoreColor = if (dark) Color(0xFFF5FAFF) else Color(0xFFF4FAFF)
        val flakeHaloColor = if (dark) Color(0xFFCDE9FF) else Color(0xFFA7C9DF)
        // Pure white vanishes on snow cream (#FAF8F3), so light mode outlines each flake with an icy frost rim.
        val flakeRimColor = if (dark) Color(0xFFF5FAFF) else Color(0xFF6E9BBC)
        val sparklePrimary = if (dark) Color(0xFFFCD34D) else Color(0xFFC99212)
        val sparkleWarm = if (dark) Color(0xFFFEF3C7) else Color(0xFFE5B128)
        val sparkleCore = if (dark) Color(0xFFFFFDF7) else Color(0xFFFFF8DC)
        val sparklePath = remember { Path() }

        Canvas(modifier) {
            if (size.width <= 0f || size.height <= 0f) return@Canvas

            val topGlowHeight = 76.dp.toPx().coerceAtMost(size.height * 0.22f)
            val topGlowAlpha = (0.14f * clampedIntensity * (0.45f + 0.55f * frostSheen)).coerceIn(0f, 0.18f)
            if (topGlowAlpha > 0.004f) {
                drawRect(
                    brush = Brush.verticalGradient(
                        colors = listOf(
                            frostTopColor.copy(alpha = topGlowAlpha),
                            frostTopColor.copy(alpha = topGlowAlpha * 0.35f),
                            Color.Transparent,
                        ),
                        startY = 0f,
                        endY = topGlowHeight,
                    ),
                    topLeft = Offset.Zero,
                    size = Size(size.width, topGlowHeight),
                )
            }

            val t = if (reduced) 0f else elapsedSec
            val alphaBoost = (0.45f + 0.55f * clampedIntensity).coerceIn(0f, 1f)

            if (flakeCount > 0) {
                val windScale = 0.25f + windStrength * 1.35f
                val marginPx = 24.dp.toPx()
                val spanH = size.height + marginPx * 2f
                val spanW = size.width + marginPx * 2f

                for (i in 0 until flakeCount) {
                    val flake = SNOW_FIELD[i]
                    val yNorm = (flake.yFrac + t * flake.fallSpeed) % 1f
                    val y = yNorm * spanH - marginPx

                    val driftPx = if (reduced) 0f else t * (windStrength * 14f * (flake.depth + 1)).dp.toPx()
                    val swayPx = if (reduced) {
                        0f
                    } else {
                        sin(t * flake.swayFreq * TWO_PI + flake.phase) * flake.swayAmpDp.dp.toPx() * windScale
                    }
                    val rawX = flake.xFrac * size.width + driftPx + swayPx
                    val x = ((rawX + marginPx) % spanW + spanW) % spanW - marginPx

                    val radiusPx = flake.radiusDp.dp.toPx()
                    val baseAlpha = (flake.alpha * alphaBoost).coerceIn(0f, 0.85f)
                    val center = Offset(x, y)
                    val glowAlpha = baseAlpha * if (dark) 0.26f else 0.36f
                    if (flake.depth >= 1) {
                        drawCircle(flakeHaloColor.copy(alpha = glowAlpha), radiusPx * if (dark) 2.1f else 1.6f, center)
                    }

                    if (flake.depth == 2) {
                        // Near flakes become six-arm crystals that turn slowly as they fall.
                        drawCrystal(
                            center = center,
                            arm = radiusPx * 1.7f,
                            angle = flake.phase + t * flake.swayFreq * 0.35f,
                            color = flakeRimColor.copy(alpha = (baseAlpha * if (dark) 1f else 0.9f).coerceAtMost(0.88f)),
                            strokeWidth = 0.9.dp.toPx(),
                        )
                        drawCircle(flakeCoreColor.copy(alpha = baseAlpha), radiusPx * 0.45f, center)
                    } else {
                        drawCircle(flakeCoreColor.copy(alpha = baseAlpha), radiusPx, center)
                        if (!dark) {
                            drawCircle(
                                color = flakeRimColor.copy(alpha = (baseAlpha * 0.72f).coerceAtMost(0.62f)),
                                radius = radiusPx,
                                center = center,
                                style = Stroke(width = 0.75.dp.toPx()),
                            )
                        }
                    }
                }
            }

            // Subtle twinkling 4-point New Year champagne-gold sparkles.
            if (sparkleCount > 0 && sparkleAmount > 0.02f) {
                val goldBoost = (0.45f + 0.55f * goldLevel).coerceIn(0f, 1f)
                for (i in 0 until sparkleCount) {
                    val sparkle = SPARKLE_FIELD[i]
                    val wave = if (reduced) {
                        0.5f + 0.5f * sin(sparkle.phase)
                    } else {
                        0.5f + 0.5f * sin(t * sparkle.twinkleFreq * TWO_PI + sparkle.phase)
                    }
                    // Squared sine wave makes sparkles linger softly and briefly glimmer like midnight champagne stars.
                    val pulse = 0.22f + 0.78f * (wave * wave)
                    val cx = sparkle.xFrac * size.width
                    val cy = sparkle.yFrac * size.height
                    val arm = sparkle.armDp.dp.toPx() * (0.72f + 0.36f * pulse)
                    val waist = arm * 0.19f
                    val starAlpha = (sparkle.alpha * pulse * alphaBoost * goldBoost * if (dark) 0.92f else 0.72f)
                        .coerceIn(0f, 0.82f)
                    if (starAlpha <= 0.02f) continue

                    val starColor = lerp(sparklePrimary, sparkleWarm, sparkle.warmShift)
                    drawCircle(
                        color = starColor.copy(alpha = starAlpha * if (dark) 0.24f else 0.16f),
                        radius = arm * 1.15f,
                        center = Offset(cx, cy),
                    )

                    sparklePath.reset()
                    sparklePath.moveTo(cx, cy - arm)
                    sparklePath.cubicTo(cx + waist * 0.4f, cy - waist, cx + waist, cy - waist * 0.4f, cx + arm, cy)
                    sparklePath.cubicTo(cx + waist, cy + waist * 0.4f, cx + waist * 0.4f, cy + waist, cx, cy + arm)
                    sparklePath.cubicTo(cx - waist * 0.4f, cy + waist, cx - waist, cy + waist * 0.4f, cx - arm, cy)
                    sparklePath.cubicTo(cx - waist, cy - waist * 0.4f, cx - waist * 0.4f, cy - waist, cx, cy - arm)
                    sparklePath.close()

                    if (sparkle.armDp > 5.6f) {
                        // Largest stars get faint long rays so they read as midnight starbursts.
                        val ray = arm * 1.75f
                        val rayColor = starColor.copy(alpha = starAlpha * 0.32f)
                        val rayWidth = 0.6.dp.toPx()
                        drawLine(rayColor, Offset(cx - ray, cy), Offset(cx + ray, cy), rayWidth, StrokeCap.Round)
                        drawLine(rayColor, Offset(cx, cy - ray), Offset(cx, cy + ray), rayWidth, StrokeCap.Round)
                    }
                    drawPath(sparklePath, color = starColor.copy(alpha = starAlpha))
                    drawCircle(
                        color = sparkleCore.copy(alpha = (starAlpha * 1.08f).coerceAtMost(0.9f)),
                        radius = (arm * 0.16f).coerceAtLeast(0.75.dp.toPx()),
                        center = Offset(cx, cy),
                    )
                }
            }
        }
    }
}

private fun DrawScope.drawCrystal(center: Offset, arm: Float, angle: Float, color: Color, strokeWidth: Float) {
    for (k in 0 until 3) {
        val a = angle + k * (TWO_PI / 6f)
        val dx = cos(a) * arm
        val dy = sin(a) * arm
        drawLine(color, Offset(center.x - dx, center.y - dy), Offset(center.x + dx, center.y + dy), strokeWidth, StrokeCap.Round)
    }
}
