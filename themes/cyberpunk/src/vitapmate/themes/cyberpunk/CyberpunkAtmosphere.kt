package vitapmate.themes.cyberpunk

import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.AtmosphereRenderer
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.isReducedMotion
import kotlin.math.PI
import kotlin.math.sin

private const val TWO_PI = (2.0 * PI).toFloat()
private const val MAX_MOTES = 22

/** Fraction of the screen height where the perspective floor meets the flat grid. */
private const val HORIZON = 0.7f

/** Seconds for the scan beam to cross the screen once. */
private const val SWEEP_SECONDS = 16f

private class Mote(
    val xFrac: Float,
    val yFrac: Float,
    val rise: Float,
    val sizeDp: Float,
    val phase: Float,
    val twinkle: Float,
    val magenta: Boolean,
)

// Deterministic hash-spread field so motes never allocate or jump between frames.
private val MOTES: List<Mote> = List(MAX_MOTES) { i ->
    val h1 = ((i * 73 + 19) % 101) / 101f
    val h2 = ((i * 41 + 29) % 97) / 97f
    val h3 = ((i * 59 + 13) % 89) / 89f
    Mote(
        xFrac = 0.04f + h1 * 0.92f,
        yFrac = h2,
        rise = 0.006f + h3 * 0.014f,
        sizeDp = 1.2f + h3 * 1.4f,
        phase = h1 * TWO_PI + h2 * 3.3f,
        twinkle = 0.25f + h2 * 0.5f,
        magenta = i % 3 == 0,
    )
}

/**
 * HUD Grid atmosphere: a faint coordinate grid that fades into a perspective floor, corner
 * telemetry brackets with edge rulers, CRT scanlines (dark only), a slow scan beam and drifting
 * neon motes. Geometry is cached per size; the beam and motes freeze when motion is reduced.
 */
object CyberGridAtmosphere : AtmosphereRenderer {
    override val id = CYBER_GRID_ID
    override val label = "HUD Grid"
    override val params = CyberParams

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) = CyberGridOverlay(modifier, intensity)
}

private class HudGrid(
    val minor: Path,
    val major: Path,
    val floor: Path,
    val scanlines: Path,
    val brackets: Path,
    val rulers: Path,
    val horizonY: Float,
)

@Composable
private fun CyberGridOverlay(modifier: Modifier, intensity: Float) {
    val t = LocalDesign.current.cyberTuning()
    val ink = cyberInk()
    val dark = ink.dark
    val k = intensity.coerceIn(0f, 1f)
    if (k <= 0.01f) return
    val reduced = isReducedMotion()

    val clock = remember { mutableFloatStateOf(0f) }
    LaunchedEffect(reduced) {
        if (reduced) return@LaunchedEffect
        var lastNs = 0L
        while (true) {
            withFrameNanos { now ->
                if (lastNs != 0L) {
                    val dt = ((now - lastNs) / 1_000_000_000f).coerceIn(0f, 0.05f)
                    clock.floatValue = (clock.floatValue + dt) % 3600f
                }
                lastNs = now
            }
        }
    }

    val gridColor = ink.cyan.copy(alpha = (if (dark) 0.05f else 0.04f) * k)
    val majorColor = ink.cyan.copy(alpha = (if (dark) 0.085f else 0.065f) * k)
    val floorColor = ink.cyan.copy(alpha = (if (dark) 0.11f else 0.075f) * k)
    val horizonColor = ink.cyan.copy(alpha = (if (dark) 0.18f else 0.12f) * k)
    val bracketColor = ink.cyan.copy(alpha = (if (dark) 0.32f else 0.26f) * k)
    val rulerColor = ink.cyan.copy(alpha = (if (dark) 0.18f else 0.14f) * k)
    val magentaMark = ink.magenta.copy(alpha = (if (dark) 0.38f else 0.3f) * k * t.chroma)
    val scanlineColor = Color.Black.copy(alpha = 0.1f * t.scan * k)
    val beamColor = ink.cyan.copy(alpha = (if (dark) 0.06f else 0.045f) * t.scan * k)
    val beamLine = ink.cyan.copy(alpha = (if (dark) 0.12f else 0.08f) * t.scan * k)
    val moteCyan = ink.cyan.copy(alpha = (if (dark) 0.55f else 0.35f) * k * (0.4f + 0.6f * t.glow))
    val moteMagenta = ink.magenta.copy(alpha = (if (dark) 0.55f else 0.35f) * k * t.chroma)
    val moteCount = (MAX_MOTES * (0.4f + 0.6f * k)).toInt().coerceIn(0, MAX_MOTES)

    Spacer(
        modifier.drawWithCache {
            val grid = buildHudGrid(size, this, dark)
            val hair = 0.75.dp.toPx()
            val topFade = { c: Color ->
                Brush.verticalGradient(listOf(c, c.copy(alpha = c.alpha * 0.45f), Color.Transparent), startY = 0f, endY = grid.horizonY)
            }
            val minorBrush = topFade(gridColor)
            val majorBrush = topFade(majorColor)
            val floorBrush = Brush.verticalGradient(listOf(Color.Transparent, floorColor), startY = grid.horizonY, endY = size.height)
            val horizonBrush = Brush.horizontalGradient(listOf(Color.Transparent, horizonColor, Color.Transparent))
            val hairStroke = Stroke(width = hair)
            val majorStroke = Stroke(width = hair * 1.4f)
            val bracketStroke = Stroke(width = 1.2.dp.toPx(), cap = StrokeCap.Butt, join = StrokeJoin.Miter)
            val markSize = 3.dp.toPx()
            val markInset = 12.dp.toPx()
            val beamH = 120.dp.toPx()
            val sway = 6.dp.toPx()

            onDrawBehind {
                drawPath(grid.minor, minorBrush, style = hairStroke)
                drawPath(grid.major, majorBrush, style = majorStroke)
                drawPath(grid.floor, floorBrush, style = hairStroke)
                drawLine(horizonBrush, Offset(0f, grid.horizonY), Offset(size.width, grid.horizonY), hair * 1.6f)
                if (dark && scanlineColor.alpha > ALPHA_EPS) drawPath(grid.scanlines, scanlineColor)
                drawPath(grid.rulers, rulerColor, style = hairStroke)
                drawPath(grid.brackets, bracketColor, style = bracketStroke)
                if (magentaMark.alpha > ALPHA_EPS) {
                    // Magenta lock-on squares at the top-right and bottom-left telemetry corners.
                    drawRect(magentaMark, Offset(size.width - markInset - markSize, markInset + 22.dp.toPx()), Size(markSize, markSize))
                    drawRect(magentaMark, Offset(markInset, size.height - markInset - 22.dp.toPx() - markSize), Size(markSize, markSize))
                }

                // Reading the clock only here keeps per-frame work to a redraw; the paths stay cached.
                val time = clock.floatValue
                if (beamColor.alpha > ALPHA_EPS) {
                    val sweep = if (reduced) 0.32f else (time / SWEEP_SECONDS) % 1f
                    val cy = -beamH / 2f + sweep * (size.height + beamH)
                    drawRect(
                        Brush.verticalGradient(
                            listOf(Color.Transparent, beamColor, Color.Transparent),
                            startY = cy - beamH / 2f,
                            endY = cy + beamH / 2f,
                        ),
                        topLeft = Offset(0f, cy - beamH / 2f),
                        size = Size(size.width, beamH),
                    )
                    drawLine(
                        Brush.horizontalGradient(listOf(Color.Transparent, beamLine, Color.Transparent)),
                        Offset(0f, cy),
                        Offset(size.width, cy),
                        1.dp.toPx(),
                    )
                }

                for (i in 0 until moteCount) {
                    val m = MOTES[i]
                    val base = if (m.magenta) moteMagenta else moteCyan
                    if (base.alpha <= ALPHA_EPS) continue
                    val y = (((m.yFrac - time * m.rise) % 1f) + 1f) % 1f * size.height
                    val x = m.xFrac * size.width + sin(time * 0.3f + m.phase) * sway
                    val pulse = 0.35f + 0.65f * (0.5f + 0.5f * sin(time * m.twinkle * TWO_PI + m.phase))
                    val d = m.sizeDp.dp.toPx()
                    val c = base.copy(alpha = base.alpha * pulse)
                    drawCircle(c.copy(alpha = c.alpha * 0.25f), radius = d * 2.2f, center = Offset(x, y))
                    drawRect(c, Offset(x - d / 2f, y - d / 2f), Size(d, d))
                }
            }
        },
    )
}

/**
 * Builds the static HUD geometry for [size]: a 32dp grid (major every fourth line) above the
 * horizon, a perspective floor below it, 1px scanlines every 3dp, chamfered corner brackets with
 * crosshairs and status dashes, and tick rulers down both edges.
 */
private fun buildHudGrid(size: Size, density: Density, dark: Boolean): HudGrid = with(density) {
    val w = size.width
    val h = size.height
    val horizonY = h * HORIZON
    val cell = 32.dp.toPx()

    val minor = Path()
    val major = Path()
    var col = 1
    var x = cell
    while (x < w) {
        val target = if (col % 4 == 0) major else minor
        target.moveTo(x, 0f)
        target.lineTo(x, horizonY)
        x += cell
        col++
    }
    var row = 1
    var y = cell
    while (y < horizonY) {
        val target = if (row % 4 == 0) major else minor
        target.moveTo(0f, y)
        target.lineTo(w, y)
        y += cell
        row++
    }

    // Rays leave a vanishing point above the horizon so the floor tilts toward the viewer.
    val floor = Path()
    val vpX = w / 2f
    val vpY = horizonY - h * 0.08f
    val rayStep = cell * 1.6f
    val rays = (w / rayStep).toInt() + 4
    val reach = (horizonY - vpY) / (h - vpY)
    for (i in -rays..rays) {
        val bottomX = vpX + i * rayStep * 1.8f
        floor.moveTo(vpX + (bottomX - vpX) * reach, horizonY)
        floor.lineTo(bottomX, h)
    }
    val bands = 9
    for (j in 1..bands) {
        val f = j / bands.toFloat()
        val fy = horizonY + (h - horizonY) * f * f
        floor.moveTo(0f, fy)
        floor.lineTo(w, fy)
    }

    val scanlines = Path()
    if (dark) {
        val px = 1.dp.toPx().coerceAtLeast(1f)
        val step = 3.dp.toPx().coerceAtLeast(3f)
        var sy = 0f
        while (sy < h) {
            scanlines.addRect(Rect(0f, sy, w, sy + px))
            sy += step
        }
    }

    val brackets = Path()
    val m = 12.dp.toPx()
    val leg = 18.dp.toPx()
    val bevel = 4.dp.toPx()
    // Each corner: a chamfered L, a small crosshair inside it and three status dashes along the top/bottom.
    for (corner in 0 until 4) {
        val sx = if (corner == 1 || corner == 2) -1f else 1f
        val sy = if (corner >= 2) -1f else 1f
        val ox = if (sx > 0f) m else w - m
        val oy = if (sy > 0f) m else h - m
        brackets.moveTo(ox, oy + sy * leg)
        brackets.lineTo(ox, oy + sy * bevel)
        brackets.lineTo(ox + sx * bevel, oy)
        brackets.lineTo(ox + sx * leg, oy)
        val cx = ox + sx * 26.dp.toPx()
        val cy = oy + sy * 26.dp.toPx()
        val arm = 4.dp.toPx()
        brackets.moveTo(cx - arm, cy)
        brackets.lineTo(cx + arm, cy)
        brackets.moveTo(cx, cy - arm)
        brackets.lineTo(cx, cy + arm)
        val dash = 4.dp.toPx()
        for (d in 0 until 3) {
            val dx = ox + sx * (leg + 6.dp.toPx() + d * (dash + 3.dp.toPx()))
            brackets.moveTo(dx, oy)
            brackets.lineTo(dx + sx * dash, oy)
        }
    }

    val rulers = Path()
    val tick = 24.dp.toPx()
    val shortTick = 4.dp.toPx()
    val longTick = 8.dp.toPx()
    var ty = m + 56.dp.toPx()
    var n = 0
    while (ty < h - m - 56.dp.toPx()) {
        val len = if (n % 4 == 0) longTick else shortTick
        rulers.moveTo(2.dp.toPx(), ty)
        rulers.lineTo(2.dp.toPx() + len, ty)
        rulers.moveTo(w - 2.dp.toPx(), ty)
        rulers.lineTo(w - 2.dp.toPx() - len, ty)
        ty += tick
        n++
    }

    HudGrid(minor, major, floor, scanlines, brackets, rulers, horizonY)
}
