package vitapmate.themes.notebook

import androidx.compose.foundation.layout.Spacer
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PointMode
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.AtmosphereRenderer
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.isReducedMotion
import kotlin.math.PI
import kotlin.math.roundToInt
import kotlin.math.sin

private data class Mote(
    val xFrac: Float,
    val yFrac: Float,
    val sizeDp: Float,
    val riseSpeed: Float,
    val swayDp: Float,
    val swayFreq: Float,
    val phase: Float,
    val alpha: Float,
    val flake: Boolean,
)

private const val MAX_MOTES = 26
private const val TWO_PI = (2.0 * PI).toFloat()

// Deterministic field so the overlay allocates nothing per frame and looks the same every launch.
private val MOTE_FIELD: List<Mote> = List(MAX_MOTES) { i ->
    val h1 = ((i * 73 + 19) % 101) / 101f
    val h2 = ((i * 41 + 29) % 97) / 97f
    val h3 = ((i * 59 + 13) % 89) / 89f
    Mote(
        xFrac = h1,
        yFrac = h2,
        sizeDp = 0.9f + h3 * 1.6f,
        riseSpeed = 0.006f + h2 * 0.01f,
        swayDp = 4f + h1 * 8f,
        swayFreq = 0.05f + h3 * 0.08f,
        phase = h1 * TWO_PI + h3 * 2.3f,
        alpha = 0.35f + h3 * 0.45f,
        flake = i % 4 == 0,
    )
}

/**
 * Graph-paper dot grid (strongest under the header, fading down the page so content stays clean)
 * with paper flecks by day and chalk dust by night drifting slowly upward. The grid is cached per
 * size; only the motes redraw, and they hold still under reduced motion.
 */
object NotebookAtmosphere : AtmosphereRenderer {
    override val id = NOTEBOOK_GRID_ATMOSPHERE_ID
    override val label = "Graph & Dust"
    override val params = listOf(ParamLines, ParamHighlighter)

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) {
        val design = LocalDesign.current
        val dark = MaterialTheme.colorScheme.isDark()
        val reduced = isReducedMotion()
        val lines = design.param(PARAM_LINES, DEFAULT_LINES)
        val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
        val level = intensity.coerceIn(0f, 1f)
        val moteCount = (MAX_MOTES * level).roundToInt().coerceIn(0, MAX_MOTES)

        var elapsed by remember { mutableFloatStateOf(0f) }
        LaunchedEffect(reduced) {
            if (reduced) return@LaunchedEffect
            var last = 0L
            while (true) {
                withFrameNanos { now ->
                    if (last != 0L) {
                        val dt = ((now - last) / 1_000_000_000f).coerceIn(0f, 0.05f)
                        elapsed = (elapsed + dt) % 3600f
                    }
                    last = now
                }
            }
        }

        val dotColor = ruleColor(dark).copy(alpha = (if (dark) 0.16f else 0.4f) * lines * level)
        val marginTint = marginColor(dark).copy(alpha = (if (dark) 0.1f else 0.16f) * lines * level)
        val dust = if (dark) ChalkCream else InkNavy
        val warm = highlighterColor(dark)

        Spacer(
            modifier.drawWithCache {
                val step = 18.dp.toPx()
                val fadeEnd = (size.height * 0.5f).coerceAtLeast(step)
                // Dots are bucketed by row band so the fade is a few drawPoints calls, not one per dot.
                val bands = List(6) { mutableListOf<Offset>() }
                var y = step
                while (y < fadeEnd) {
                    val band = ((y / fadeEnd) * bands.size).toInt().coerceIn(0, bands.lastIndex)
                    var x = step / 2f
                    while (x < size.width) {
                        bands[band].add(Offset(x, y))
                        x += step
                    }
                    y += step
                }
                val dot = 1.6.dp.toPx()
                val marginX = 22.dp.toPx()
                onDrawBehind {
                    if (dotColor.alpha > 0.004f) {
                        bands.forEachIndexed { i, points ->
                            val fade = 1f - i / bands.size.toFloat()
                            drawPoints(points, PointMode.Points, dotColor.copy(alpha = dotColor.alpha * fade), dot, StrokeCap.Round)
                        }
                        drawLine(
                            brush = Brush.verticalGradient(listOf(marginTint, Color.Transparent), startY = 0f, endY = fadeEnd),
                            start = Offset(marginX, 0f),
                            end = Offset(marginX, fadeEnd),
                            strokeWidth = 1.dp.toPx(),
                        )
                    }
                    val t = if (reduced) 0f else elapsed
                    for (i in 0 until moteCount) {
                        val mote = MOTE_FIELD[i]
                        val yNorm = ((mote.yFrac - t * mote.riseSpeed) % 1f + 1f) % 1f
                        val sway = if (reduced) 0f else sin(t * mote.swayFreq * TWO_PI + mote.phase) * mote.swayDp.dp.toPx()
                        val center = Offset(mote.xFrac * size.width + sway, yNorm * size.height)
                        val a = mote.alpha * level * if (dark) 0.42f else 0.2f
                        if (mote.flake) {
                            // Paper fleck / chalk chip: a short slanted dash catching the light.
                            val len = mote.sizeDp.dp.toPx() * 2.2f
                            drawLine(
                                color = warm.copy(alpha = a * (0.5f + 0.5f * highlight)),
                                start = Offset(center.x - len / 2f, center.y + len / 4f),
                                end = Offset(center.x + len / 2f, center.y - len / 4f),
                                strokeWidth = mote.sizeDp.dp.toPx() * 0.8f,
                                cap = StrokeCap.Round,
                            )
                        } else {
                            drawCircle(dust.copy(alpha = a), mote.sizeDp.dp.toPx(), center)
                        }
                    }
                }
            },
        )
    }
}
