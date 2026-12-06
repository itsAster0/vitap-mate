package vitapmate.themes.nothing

import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Spacer
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.PointMode
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.AtmosphereRenderer
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.isReducedMotion
import kotlin.math.cos
import kotlin.math.sin

/**
 * Fine dot-matrix grid with two Glyph LED clusters (an arc hugging the right edge and a short bar
 * on the left). The clusters breathe slowly with the Glyph pulse knob and stay still under reduced
 * motion. Drawn over content, so every alpha stays in texture territory.
 */
object NothingMatrixAtmosphere : AtmosphereRenderer {
    override val id = NOTHING_MATRIX_ID
    override val label = "LED Matrix"
    override val params = NothingParams

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) {
        val clamped = intensity.coerceIn(0f, 1f)
        if (clamped <= 0.01f) return
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.isNothingDark()
        val tuning = LocalDesign.current.nothingTuning()
        val breathing = !isReducedMotion() && tuning.glyph > 0.01f
        val breath: State<Float> = if (breathing) {
            rememberInfiniteTransition(label = "nothing.matrix").animateFloat(
                initialValue = 0f,
                targetValue = 1f,
                animationSpec = infiniteRepeatable(tween(4200, easing = FastOutSlowInEasing), RepeatMode.Reverse),
                label = "nothing.matrix.breath",
            )
        } else {
            remember { mutableFloatStateOf(0.5f) }
        }
        val grid = scheme.onBackground.copy(alpha = (if (dark) 0.07f else 0.055f) * clamped)
        val glyphInk = scheme.onBackground
        val glyphBase = (if (dark) 0.10f else 0.08f) * clamped
        val amplitude = 0.55f * tuning.glyph

        Spacer(
            modifier.drawWithCache {
                val pitch = 14.dp.toPx()
                val gridDot = 1.4.dp.toPx()
                val gridPoints = matrixPoints(size, pitch)
                val arc = glyphArc(size, pitch)
                val bar = glyphBar(size, pitch)
                val clusterR = 1.5.dp.toPx()
                val ledR = 2.dp.toPx()
                onDrawBehind {
                    drawPoints(gridPoints, PointMode.Points, grid, strokeWidth = gridDot, cap = StrokeCap.Round)
                    val b = breath.value
                    // Opposite phases so one cluster brightens while the other dims.
                    val arcAlpha = glyphBase * (1f - amplitude + amplitude * b)
                    val barAlpha = glyphBase * (1f - amplitude + amplitude * (1f - b))
                    arc.forEach { drawCircle(glyphInk.copy(alpha = arcAlpha), clusterR, it) }
                    bar.forEach { drawCircle(glyphInk.copy(alpha = barAlpha), clusterR, it) }
                    // Kept far below the UI LEDs' strength so it never reads as a notification badge.
                    arc.lastOrNull()?.let { tip ->
                        drawCircle(NothingRed.copy(alpha = 0.30f * tuning.red * clamped * (0.5f + 0.5f * b)), ledR, tip)
                    }
                }
            },
        )
    }
}

private fun matrixPoints(size: Size, pitch: Float): List<Offset> {
    val points = ArrayList<Offset>()
    var y = pitch / 2f
    while (y < size.height) {
        var x = pitch / 2f
        while (x < size.width) {
            points.add(Offset(x, y))
            x += pitch
        }
        y += pitch
    }
    return points
}

/** A quarter-ring of LEDs whose centre sits just off the right edge, a third of the way down. */
private fun glyphArc(size: Size, pitch: Float): List<Offset> {
    val center = Offset(size.width + pitch, size.height * 0.30f)
    val radius = pitch * 4.5f
    val count = 9
    return List(count) { i ->
        val a = (140f + i * 80f / (count - 1)) * (TWO_PI / 360f)
        Offset(center.x + radius * cos(a), center.y + radius * sin(a))
    }
}

/** A short horizontal LED bar on the left edge, low on the screen, snapped to the grid. */
private fun glyphBar(size: Size, pitch: Float): List<Offset> {
    val y = (size.height * 0.78f / pitch).toInt() * pitch + pitch / 2f
    return List(5) { i -> Offset(pitch / 2f + i * pitch, y) }
}
