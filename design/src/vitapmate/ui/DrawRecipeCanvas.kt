package vitapmate.ui

import androidx.compose.animation.core.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.random.Random
import vitapmate.core.AnimCurve
import vitapmate.core.AnimProp
import vitapmate.core.AnimSource
import vitapmate.core.DrawAnim
import vitapmate.core.DrawColor
import vitapmate.core.DrawLayer
import vitapmate.core.DrawOp
import vitapmate.core.DrawPoint
import vitapmate.core.DrawRecipe
import vitapmate.core.DrawStroke
import vitapmate.ui.system.rememberIsResumed

// A script may ask for 512 columns on a tall canvas; more dots than this are finer than a phone shows.
private const val MAX_GRID_DOTS = 20_000f

private const val MS_PER_SECOND = 1000.0

private typealias LayerPainter = DrawScope.(alpha: Float, trim: Float) -> Unit

/**
 * A [DrawRecipe] over the whole of [modifier], clipped to it. The shapes are laid out once per size;
 * a frame of an animation only draws them again, with no recomposition. [pressProgress],
 * [scrollProgress] (a node's or control's own progress) and [params] (theme sliders, each 0 to 1 of
 * its range) drive the animations bound to them. With [reducedMotion], and while the app is in the
 * background, time stands still. [strength] multiplies every layer's alpha.
 */
@Composable
fun DrawRecipeCanvas(
    recipe: DrawRecipe,
    modifier: Modifier,
    pressProgress: Float = 0f,
    scrollProgress: Float = 0f,
    reducedMotion: Boolean = false,
    params: Map<String, Float> = emptyMap(),
    strength: Float = 1f,
) = Spacer(modifier.clipToBounds().drawRecipe(recipe, pressProgress, scrollProgress, reducedMotion, params, strength))

/** [DrawRecipeCanvas] behind what this draws, as a surface's fill, at its size and unclipped. */
@Composable
fun Modifier.drawRecipe(
    recipe: DrawRecipe,
    pressProgress: Float = 0f,
    scrollProgress: Float = 0f,
    reducedMotion: Boolean = false,
    params: Map<String, Float> = emptyMap(),
    strength: Float = 1f,
): Modifier {
    val colors = drawColors()
    val font = MaterialTheme.typography.displayLarge.fontFamily
    val measurer = rememberTextMeasurer()
    val time = rememberDrawTime(!reducedMotion && recipe.layers.any { it.moves })
    val press = rememberUpdatedState(pressProgress)
    val progress = rememberUpdatedState(scrollProgress)
    val knobs = rememberUpdatedState(params)
    val gain = rememberUpdatedState(strength)
    return drawWithCache {
        val layers = recipe.layers.map { layer ->
            Triple(layer, pivotOf(layer.op, size), painterOf(layer, colors, time) { text, style -> measurer.measure(text, style.copy(fontFamily = font)) })
        }
        onDrawBehind {
            layers.forEach { (layer, pivot, paint) ->
                fun at(prop: AnimProp, still: Float): Float {
                    val anim = layer.anims.firstOrNull { it.prop == prop } ?: return still
                    return anim.valueAt(time, press, progress, knobs)
                }
                val alpha = (layer.alpha.toFloat() * at(AnimProp.ALPHA, 1f) * gain.value).coerceIn(0f, 1f)
                if (alpha <= 0f) return@forEach
                val trim = at(AnimProp.TRIM, 1f).coerceIn(0f, 1f)
                if (layer.anims.all { it.prop == AnimProp.ALPHA || it.prop == AnimProp.TRIM }) {
                    paint(alpha, trim)
                } else {
                    withTransform({
                        translate(at(AnimProp.TRANSLATE_X, 0f) * size.width, at(AnimProp.TRANSLATE_Y, 0f) * size.height)
                        rotate(at(AnimProp.ROTATE, 0f), pivot)
                        scale(at(AnimProp.SCALE, 1f), pivot)
                    }) { paint(alpha, trim) }
                }
            }
        }
    }
}

/** The theme's colour for each [DrawColor]. */
@Composable
internal fun drawColors(): Map<DrawColor, Color> {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val colors = AppTheme.colors
    return remember(scheme, tones, colors) {
        DrawColor.entries.associateWith {
            when (it) {
                DrawColor.PRIMARY -> scheme.primary
                DrawColor.ON_PRIMARY -> scheme.onPrimary
                DrawColor.ACCENT -> tones.accent
                DrawColor.SUCCESS -> tones.success.base
                DrawColor.WARNING -> tones.warning.base
                DrawColor.DANGER -> tones.danger.base
                DrawColor.LAB -> tones.lab.base
                DrawColor.SURFACE -> scheme.surface
                DrawColor.CARD -> colors.card
                DrawColor.ON_SURFACE -> scheme.onSurface
                DrawColor.MUTED -> colors.mutedForeground
                DrawColor.OUTLINE -> scheme.outline
                DrawColor.SHADOW -> tones.shadow
            }
        }
    }
}

private val DrawLayer.moves: Boolean
    get() = anims.any { it.source is AnimSource.Time } || (op as? DrawOp.Particles)?.drifts == true

private val DrawOp.Particles.drifts: Boolean get() = dx != 0.0 || dy != 0.0

/** Milliseconds drawn so far; stops while not [running] and goes on from there. Read it only while drawing. */
@Composable
private fun rememberDrawTime(running: Boolean): LongState {
    val time = remember { mutableLongStateOf(0L) }
    if (running && rememberIsResumed()) {
        LaunchedEffect(time) {
            var last = withInfiniteAnimationFrameMillis { it }
            while (true) {
                withInfiniteAnimationFrameMillis {
                    time.longValue += it - last
                    last = it
                }
            }
        }
    }
    return time
}

private fun DrawAnim.valueAt(time: LongState, press: State<Float>, progress: State<Float>, params: State<Map<String, Float>>): Float =
    valueAt(
        when (val s = source) {
            is AnimSource.Time -> (time.longValue % s.periodMs.toLong()) / s.periodMs.toFloat()
            AnimSource.Press -> press.value
            AnimSource.Progress -> progress.value
            is AnimSource.Param -> params.value[s.key] ?: 1f
        },
    )

/** The property when the source is at [source], 0 to 1. Only time goes round; the others stop at their ends. */
internal fun DrawAnim.valueAt(source: Float): Float {
    val moved = source + phase.toFloat()
    val t = if (this.source is AnimSource.Time) moved.mod(1f) else moved.coerceIn(0f, 1f)
    val eased = when (curve) {
        AnimCurve.LINEAR -> t
        AnimCurve.EASE_OUT -> 1f - (1f - t).pow(3)
        AnimCurve.PING_PONG -> 1f - abs(2f * t - 1f)
        AnimCurve.SINE -> (1f - cos(2f * PI.toFloat() * t)) / 2f
    }
    return (from + (to - from) * eased).toFloat()
}

private fun pivotOf(op: DrawOp, size: Size): Offset = when (op) {
    is DrawOp.Line -> (op.from.on(size) + op.to.on(size)) / 2f
    is DrawOp.Rect -> Offset(((op.x + op.w / 2) * size.width).toFloat(), ((op.y + op.h / 2) * size.height).toFloat())
    is DrawOp.Circle -> DrawPoint(op.x, op.y).on(size)
    is DrawOp.TextMark -> DrawPoint(op.x, op.y).on(size)
    is DrawOp.Path -> {
        val xs = op.points.map { it.x }
        val ys = op.points.map { it.y }
        if (xs.isEmpty()) size.center else DrawPoint((xs.min() + xs.max()) / 2, (ys.min() + ys.max()) / 2).on(size)
    }
    is DrawOp.DotGrid, is DrawOp.Lines, is DrawOp.Gradient, is DrawOp.Particles -> size.center
}

private fun DrawPoint.on(size: Size) = Offset((x * size.width).toFloat(), (y * size.height).toFloat())

/** Lays [layer] out for this size; what it returns only draws. */
private fun CacheDrawScope.painterOf(
    layer: DrawLayer,
    colors: Map<DrawColor, Color>,
    time: LongState,
    measure: (String, TextStyle) -> TextLayoutResult,
): LayerPainter {
    val color = colors.getValue(layer.color)
    val side = size.minDimension
    val line = Stroke(widthOf(layer.stroke ?: DrawStroke.THIN), cap = StrokeCap.Round, join = StrokeJoin.Round)
    val style = if (layer.stroke == null) Fill else line
    return when (val op = layer.op) {
        is DrawOp.Line -> {
            val from = op.from.on(size)
            val to = op.to.on(size);
            { alpha, trim -> if (trim > 0f) drawLine(color, from, lerp(from, to, trim), line.width, StrokeCap.Round, alpha = alpha) }
        }
        is DrawOp.Rect -> {
            val at = DrawPoint(op.x, op.y).on(size)
            val box = Size((op.w * size.width).toFloat(), (op.h * size.height).toFloat())
            val corner = CornerRadius((op.corner * side).toFloat());
            { alpha, _ -> drawRoundRect(color, at, box, corner, style, alpha) }
        }
        is DrawOp.Circle -> {
            val at = DrawPoint(op.x, op.y).on(size)
            val r = (op.r * side).toFloat();
            { alpha, _ -> drawCircle(color, r, at, alpha, style) }
        }
        is DrawOp.Path -> pathPainter(op, color, if (op.closed) style else line)
        is DrawOp.DotGrid -> dotsPainter(gridDots(op.columns.toInt(), size), (op.r * side).toFloat(), color, style)
        is DrawOp.Lines -> {
            val ends = parallelLines(op.count.toInt(), op.angle, size);
            { alpha, _ -> drawPoints(ends, PointMode.Lines, color, line.width, StrokeCap.Round, alpha = alpha) }
        }
        is DrawOp.Gradient -> {
            val brush = gradientBrush(op, colors, size);
            { alpha, _ -> drawRect(brush, alpha = alpha) }
        }
        is DrawOp.Particles -> {
            val random = Random(op.seed.toInt())
            val seeds = List(op.count.toInt()) { Offset(random.nextFloat(), random.nextFloat()) }
            val r = (op.r * side).toFloat()
            if (op.drifts) {
                { alpha, _ -> dotsPainter(drifted(seeds, op, time.longValue / MS_PER_SECOND, r, size), r, color, style)(alpha, 1f) }
            } else {
                dotsPainter(seeds.map { Offset(it.x * size.width, it.y * size.height) }, r, color, style)
            }
        }
        is DrawOp.TextMark -> {
            val text = measure(op.text, TextStyle(fontSize = (op.size * side).toFloat().toSp(), fontWeight = FontWeight.Bold))
            val at = DrawPoint(op.x, op.y).on(size)
            val corner = at - Offset(text.size.width / 2f, text.size.height / 2f)
            val angle = op.angle.toFloat();
            { alpha, _ -> rotate(angle, at) { drawText(text, color, corner, alpha, drawStyle = style) } }
        }
    }
}

private fun CacheDrawScope.widthOf(stroke: DrawStroke): Float = when (stroke) {
    DrawStroke.HAIRLINE -> 0.5.dp
    DrawStroke.THIN -> 1.dp
    DrawStroke.MEDIUM -> 2.dp
    DrawStroke.BOLD -> 4.dp
}.toPx()

private fun CacheDrawScope.pathPainter(op: DrawOp.Path, color: Color, style: DrawStyle): LayerPainter {
    val path = pathThrough(op.points.map { it.on(size) }, op.closed, op.smooth)
    if (style is Fill) return { alpha, _ -> drawPath(path, color, alpha) }
    val measure = PathMeasure().apply { setPath(path, false) }
    val part = Path()
    return { alpha, trim ->
        if (trim >= 1f) {
            drawPath(path, color, alpha, style)
        } else if (trim > 0f) {
            part.rewind()
            measure.getSegment(0f, measure.length * trim, part, true)
            drawPath(part, color, alpha, style)
        }
    }
}

/** A path through [points]; [smooth] curves it as a Catmull-Rom spline does, so it meets every point. */
private fun pathThrough(points: List<Offset>, closed: Boolean, smooth: Boolean) = Path().apply {
    if (points.isEmpty()) return@apply
    fun at(i: Int) = if (closed) points[i.mod(points.size)] else points[i.coerceIn(points.indices)]
    moveTo(points[0].x, points[0].y)
    repeat(if (closed) points.size else points.size - 1) { i ->
        val to = at(i + 1)
        if (smooth) {
            val a = at(i) + (to - at(i - 1)) / 6f
            val b = to - (at(i + 2) - at(i)) / 6f
            cubicTo(a.x, a.y, b.x, b.y, to.x, to.y)
        } else {
            lineTo(to.x, to.y)
        }
    }
    if (closed) close()
}

private fun dotsPainter(dots: List<Offset>, r: Float, color: Color, style: DrawStyle): LayerPainter =
    if (style is Fill) {
        { alpha, _ -> drawPoints(dots, PointMode.Points, color, r * 2, StrokeCap.Round, alpha = alpha) }
    } else {
        { alpha, _ -> dots.forEach { drawCircle(color, r, it, alpha, style) } }
    }

internal fun gridDots(columns: Int, size: Size): List<Offset> {
    if (columns <= 0 || size.isEmpty()) return emptyList()
    val pitch = max(size.width / columns, sqrt(size.width * size.height / MAX_GRID_DOTS))
    val across = (size.width / pitch).roundToInt().coerceAtLeast(1)
    val down = ceil(size.height / pitch).toInt()
    return List(across * down) { Offset((it % across + 0.5f) * pitch, (it / across + 0.5f) * pitch) }
}

/** The ends of [count] lines along [angle], two by two, spread over all of [size]. */
internal fun parallelLines(count: Int, angle: Double, size: Size): List<Offset> {
    val along = direction(angle)
    val across = Offset(-along.y, along.x)
    val span = abs(size.width * across.x) + abs(size.height * across.y)
    val half = along * (hypot(size.width, size.height) / 2f)
    return List(count) { size.center + across * (span * ((it + 0.5f) / count - 0.5f)) }.flatMap { listOf(it - half, it + half) }
}

private fun direction(angle: Double): Offset = (angle * PI / 180).let { Offset(cos(it).toFloat(), sin(it).toFloat()) }

private fun gradientBrush(op: DrawOp.Gradient, colors: Map<DrawColor, Color>, size: Size): Brush {
    val stops = op.stops.sortedBy { it.at }
    val at = stops.map { it.at.toFloat().coerceIn(0f, 1f) }
    val inks = stops.map { stop -> colors.getValue(stop.color).let { it.copy(alpha = it.alpha * stop.alpha.toFloat().coerceIn(0f, 1f)) } }
    if (op.radial) return ShaderBrush(RadialGradientShader(size.center, (hypot(size.width, size.height) / 2f).coerceAtLeast(1f), inks, at))
    val along = direction(op.angle)
    val half = along * ((abs(size.width * along.x) + abs(size.height * along.y)) / 2f)
    return ShaderBrush(LinearGradientShader(size.center - half, size.center + half, inks, at))
}

/** Where [seeds] are after [seconds]. They leave the canvas whole before they come back on the other side. */
private fun drifted(seeds: List<Offset>, op: DrawOp.Particles, seconds: Double, r: Float, size: Size): List<Offset> {
    fun wrap(at: Float, speed: Double, length: Float) = ((at + speed * seconds) * length).mod((length + 2 * r).toDouble()).toFloat() - r
    return seeds.map { Offset(wrap(it.x, op.dx, size.width), wrap(it.y, op.dy, size.height)) }
}
