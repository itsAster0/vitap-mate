package vitapmate.ui

import androidx.compose.animation.core.withInfiniteAnimationFrameMillis
import androidx.compose.foundation.layout.Spacer
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.node.DelegatingNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.platform.InspectorInfo
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt
import vitapmate.core.AnimCurve
import vitapmate.core.AnimProp
import vitapmate.core.AnimSource
import vitapmate.core.DrawAnim
import vitapmate.core.DrawColor
import vitapmate.core.DrawDash
import vitapmate.core.DrawLayer
import vitapmate.core.DrawOp
import vitapmate.core.DrawPoint
import vitapmate.core.DrawRecipe
import vitapmate.core.DrawStroke
import vitapmate.core.DrawUnit
import vitapmate.ui.system.rememberIsResumed

// A script may ask for 512 columns on a tall canvas; more dots than this are finer than a phone shows.
private const val MAX_GRID_DOTS = 20_000f

private const val MS_PER_SECOND = 1000.0

private typealias LayerPainter = DrawScope.(alpha: Float, trim: Float, seconds: Double) -> Unit

private val NoProgress: () -> Float = { 0f }

/**
 * The one frame loop every drawing shares, so all of them move in step and the app runs one loop
 * however many surfaces animate. It runs only while a drawing that moves is on screen and the app
 * is in front; [frozen] stops it for everyone, where it is.
 */
@Stable
class ThemeClock {
    private val time = mutableLongStateOf(0L)

    /** Milliseconds the clock has run. Read it while drawing, so only drawing follows it. */
    val millis: Long get() = time.longValue

    var frozen: Boolean by mutableStateOf(false)

    // Main thread only: the drawings that want time, in the order they came, and the one whose loop runs.
    private val riders = LinkedHashMap<Any, MutableState<Boolean>>()
    private var driver: Any? = null

    internal fun join(rider: Any, driving: MutableState<Boolean>) {
        riders[rider] = driving
        if (driver == null) elect()
    }

    internal fun leave(rider: Any) {
        riders.remove(rider)?.value = false
        if (driver === rider) {
            driver = null
            elect()
        }
    }

    private fun elect() {
        val next = riders.entries.firstOrNull() ?: return
        driver = next.key
        next.value.value = true
    }

    /** Runs the loop until cancelled. A new driver goes on from where the last one stopped. */
    internal suspend fun run() {
        var last = withInfiniteAnimationFrameMillis { it }
        while (true) {
            withInfiniteAnimationFrameMillis {
                time.longValue += it - last
                last = it
            }
        }
    }
}

// Shared by the whole app unless something provides its own.
private val AppClock = ThemeClock()

val LocalThemeClock = staticCompositionLocalOf { AppClock }

/** A clock of its own for [content]'s drawings, standing still with [reducedMotion]. */
@Composable
fun ProvideThemeClock(reducedMotion: Boolean, content: @Composable () -> Unit) {
    val clock = remember { ThemeClock() }
    clock.frozen = reducedMotion
    CompositionLocalProvider(LocalThemeClock provides clock, content = content)
}

/** Makes the clock run while this is composed and [moving]; one of those composed runs its loop. */
@Composable
private fun ThemeClock.follow(moving: Boolean) {
    val resumed = rememberIsResumed()
    val on = moving && !frozen && resumed
    val driving = remember { mutableStateOf(false) }
    if (!on) return
    DisposableEffect(this) {
        val me = Any()
        join(me, driving)
        onDispose { leave(me) }
    }
    if (driving.value) LaunchedEffect(this) { run() }
}

/**
 * A [DrawRecipe] over the whole of [modifier], clipped to it. The shapes are laid out once per size
 * and theme; a frame of an animation only draws them again, with no recomposition. [pressProgress],
 * [scrollProgress] (a node's or control's own progress, read while drawing) and [params] (theme
 * sliders, each 0 to 1 of its range) drive the animations bound to them. With [reducedMotion], and
 * while the app is in the background, time stands still. [strength] multiplies every layer's alpha.
 */
@Composable
fun DrawRecipeCanvas(
    recipe: DrawRecipe,
    modifier: Modifier,
    pressProgress: () -> Float = NoProgress,
    scrollProgress: () -> Float = NoProgress,
    reducedMotion: Boolean = false,
    params: Map<String, Float> = emptyMap(),
    strength: Float = 1f,
) = Spacer(modifier.clipToBounds().drawRecipe(recipe, pressProgress, scrollProgress, reducedMotion, params, strength))

/** [DrawRecipeCanvas] behind what this draws, as a surface's fill, at its size and unclipped. */
@Composable
fun Modifier.drawRecipe(
    recipe: DrawRecipe,
    pressProgress: () -> Float = NoProgress,
    scrollProgress: () -> Float = NoProgress,
    reducedMotion: Boolean = false,
    params: Map<String, Float> = emptyMap(),
    strength: Float = 1f,
): Modifier {
    val colors = drawColors()
    val font = MaterialTheme.typography.displayLarge.fontFamily
    val measurer = rememberTextMeasurer()
    val clock = LocalThemeClock.current
    val moving = !reducedMotion && remember(recipe) { recipe.layers.any { it.moves } }
    clock.follow(moving)
    return this then DrawRecipeElement(recipe, colors, font, measurer, clock, moving, pressProgress, scrollProgress, params, strength)
}

/** What a drawing is drawn from. Only [recipe], [colors], [font] and [measurer] lay it out again; the rest only draw. */
private data class DrawRecipeElement(
    val recipe: DrawRecipe,
    val colors: Map<DrawColor, Color>,
    val font: FontFamily?,
    val measurer: TextMeasurer,
    val clock: ThemeClock,
    val moving: Boolean,
    val press: () -> Float,
    val progress: () -> Float,
    val params: Map<String, Float>,
    val strength: Float,
) : ModifierNodeElement<DrawRecipeNode>() {
    override fun create() = DrawRecipeNode(this)

    override fun update(node: DrawRecipeNode) = node.update(this)

    override fun InspectorInfo.inspectableProperties() {
        name = "drawRecipe"
        properties["layers"] = recipe.layers.size
        properties["moving"] = moving
    }
}

/** What drives the animations in one frame; one per node, filled again each frame. */
private class FrameInputs {
    var millis = 0L
    var press = 0f
    var progress = 0f
    var params: Map<String, Float> = emptyMap()
}

private fun DrawAnim?.at(still: Float, frame: FrameInputs): Float = this?.valueAt(frame.millis, frame.press, frame.progress, frame.params) ?: still

private class DrawRecipeNode(private var spec: DrawRecipeElement) : DelegatingNode() {
    private val cache = delegate(CacheDrawModifierNode { build() })
    private val frame = FrameInputs()

    fun update(next: DrawRecipeElement) {
        val old = spec
        spec = next
        val layout = old.recipe !== next.recipe && old.recipe != next.recipe ||
            old.colors != next.colors || old.font != next.font || old.measurer !== next.measurer
        when {
            layout -> cache.invalidateDrawCache()
            old != next -> cache.invalidateDraw()
        }
    }

    private fun CacheDrawScope.build(): DrawResult {
        val laid = spec
        val plans = laid.recipe.layers.map { layer ->
            planOf(layer, laid.colors) { text, style -> laid.measurer.measure(text, style.copy(fontFamily = laid.font)) }
        }
        return onDrawBehind {
            val now = spec
            // Read only by a drawing that moves, so a still one is not drawn again every frame.
            frame.millis = if (now.moving) now.clock.millis else 0L
            frame.press = now.press()
            frame.progress = now.progress()
            frame.params = now.params
            val seconds = frame.millis / MS_PER_SECOND
            for (i in plans.indices) {
                val plan = plans[i]
                val alpha = (plan.alpha * plan.fade.at(1f, frame) * now.strength).coerceIn(0f, 1f)
                if (alpha <= 0f) continue
                val trim = plan.trim.at(1f, frame).coerceIn(0f, 1f)
                if (!plan.transforms) {
                    plan.paint(this, alpha, trim, seconds)
                } else {
                    withTransform({
                        translate(plan.moveX.at(0f, frame) * size.width, plan.moveY.at(0f, frame) * size.height)
                        rotate(plan.turn.at(0f, frame), plan.pivot)
                        scale(plan.grow.at(1f, frame), plan.pivot)
                    }) { plan.paint(this, alpha, trim, seconds) }
                }
            }
        }
    }
}

/** A layer laid out for one size, with its animations found once by what they move. */
private class LayerPlan(
    val paint: LayerPainter,
    val pivot: Offset,
    val alpha: Float,
    anims: List<DrawAnim>,
) {
    val fade = anims.firstOrNull { it.prop == AnimProp.ALPHA }
    val trim = anims.firstOrNull { it.prop == AnimProp.TRIM }
    val moveX = anims.firstOrNull { it.prop == AnimProp.TRANSLATE_X }
    val moveY = anims.firstOrNull { it.prop == AnimProp.TRANSLATE_Y }
    val turn = anims.firstOrNull { it.prop == AnimProp.ROTATE }
    val grow = anims.firstOrNull { it.prop == AnimProp.SCALE }
    val transforms = moveX != null || moveY != null || turn != null || grow != null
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

private fun DrawAnim.valueAt(millis: Long, press: Float, progress: Float, params: Map<String, Float>): Float =
    valueAt(
        when (val s = source) {
            is AnimSource.Time -> (millis % s.periodMs.toLong().coerceAtLeast(1L)) / s.periodMs.toFloat().coerceAtLeast(1f)
            AnimSource.Press -> press
            AnimSource.Progress -> progress
            is AnimSource.Param -> params[s.key] ?: 1f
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

/**
 * SplitMix64, so every platform places a seed's particles alike: Kotlin's [kotlin.random.Random]
 * is its own, and SwiftUI's is another.
 */
internal class SplitMix64(seed: Long) {
    private var state = seed.toULong()

    fun next(): ULong {
        state += 0x9E3779B97F4A7C15uL
        var z = state
        z = (z xor (z shr 30)) * 0xBF58476D1CE4E5B9uL
        z = (z xor (z shr 27)) * 0x94D049BB133111EBuL
        return z xor (z shr 31)
    }

    /** 0 until 1, from the top 24 bits, which a float holds exactly. */
    fun nextFloat(): Float = (next() shr 40).toFloat() / (1 shl 24)
}

/**
 * Where a layer's numbers land on a canvas of [size]: fractions of it (and of its shorter side for
 * lengths), or with [dp] set, dp from its start, or from its far edge when negative.
 */
private class Units(private val size: Size, private val dp: Float?) {
    fun x(v: Double): Float = along(v, size.width)

    fun y(v: Double): Float = along(v, size.height)

    fun at(p: DrawPoint) = Offset(x(p.x), y(p.y))

    fun at(px: Double, py: Double) = Offset(x(px), y(py))

    fun width(v: Double): Float = (v * (dp ?: size.width)).toFloat()

    fun height(v: Double): Float = (v * (dp ?: size.height)).toFloat()

    /** Radii, corners and text sizes. */
    fun length(v: Double): Float = (v * (dp ?: size.minDimension)).toFloat()

    private fun along(v: Double, edge: Float): Float = when {
        dp == null -> (v * edge).toFloat()
        v < 0 -> edge + (v * dp).toFloat()
        else -> (v * dp).toFloat()
    }
}

/** Lays [layer] out for this size. */
private fun CacheDrawScope.planOf(layer: DrawLayer, colors: Map<DrawColor, Color>, measure: (String, TextStyle) -> TextLayoutResult): LayerPlan {
    val units = Units(size, if (layer.unit == DrawUnit.DP) density else null)
    return LayerPlan(painterOf(layer, colors, units, measure), pivotOf(layer.op, units, size), layer.alpha.toFloat(), layer.anims)
}

private fun pivotOf(op: DrawOp, units: Units, size: Size): Offset = when (op) {
    is DrawOp.Line -> (units.at(op.from) + units.at(op.to)) / 2f
    is DrawOp.Rect -> units.at(op.x, op.y) + Offset(units.width(op.w) / 2f, units.height(op.h) / 2f)
    is DrawOp.Circle -> units.at(op.x, op.y)
    is DrawOp.TextMark -> units.at(op.x, op.y)
    is DrawOp.Path -> if (op.points.isEmpty()) {
        size.center
    } else {
        Offset(
            (op.points.minOf { units.x(it.x) } + op.points.maxOf { units.x(it.x) }) / 2f,
            (op.points.minOf { units.y(it.y) } + op.points.maxOf { units.y(it.y) }) / 2f,
        )
    }
    is DrawOp.DotGrid, is DrawOp.Lines, is DrawOp.Gradient, is DrawOp.Particles -> size.center
}

/** Lays [layer] out for this size; what it returns only draws. */
private fun CacheDrawScope.painterOf(
    layer: DrawLayer,
    colors: Map<DrawColor, Color>,
    units: Units,
    measure: (String, TextStyle) -> TextLayoutResult,
): LayerPainter {
    val color = colors.getValue(layer.color)
    val width = widthOf(layer.stroke ?: DrawStroke.THIN)
    val dash = dashOf(layer.dash, width)
    val line = Stroke(width, cap = StrokeCap.Round, join = StrokeJoin.Round, pathEffect = dash)
    val style = if (layer.stroke == null) Fill else line
    return when (val op = layer.op) {
        is DrawOp.Line -> {
            val from = units.at(op.from)
            val to = units.at(op.to);
            { alpha, trim, _ -> if (trim > 0f) drawLine(color, from, lerp(from, to, trim), width, StrokeCap.Round, dash, alpha) }
        }
        is DrawOp.Rect -> {
            val at = units.at(op.x, op.y)
            val box = Size(units.width(op.w), units.height(op.h))
            val corner = CornerRadius(units.length(op.corner));
            { alpha, _, _ -> drawRoundRect(color, at, box, corner, style, alpha) }
        }
        is DrawOp.Circle -> {
            val at = units.at(op.x, op.y)
            val r = units.length(op.r);
            { alpha, _, _ -> drawCircle(color, r, at, alpha, style) }
        }
        is DrawOp.Path -> pathPainter(op, units, color, if (op.closed) style else line)
        is DrawOp.DotGrid -> dotsPainter(gridDots(op.columns.toInt(), size, op.pitchDp?.let { (it * density).toFloat() }), units.length(op.r), color, style)
        is DrawOp.Lines -> {
            val ends = parallelLines(op.count.toInt(), op.angle, size, op.pitchDp?.let { (it * density).toFloat() });
            { alpha, _, _ -> drawPoints(ends, PointMode.Lines, color, width, StrokeCap.Round, dash, alpha) }
        }
        is DrawOp.Gradient -> {
            val brush = gradientBrush(op, colors, units, size);
            { alpha, _, _ -> drawRect(brush, alpha = alpha) }
        }
        is DrawOp.Particles -> particlesPainter(op, units, color, style)
        is DrawOp.TextMark -> {
            val text = measure(op.text, TextStyle(fontSize = units.length(op.size).toSp(), fontWeight = FontWeight.Bold))
            val at = units.at(op.x, op.y)
            val corner = at - Offset(text.size.width / 2f, text.size.height / 2f)
            val angle = op.angle.toFloat();
            { alpha, _, _ -> rotate(angle, at) { drawText(text, color, corner, alpha, drawStyle = style) } }
        }
    }
}

private fun CacheDrawScope.widthOf(stroke: DrawStroke): Float = when (stroke) {
    DrawStroke.HAIRLINE -> 0.5.dp
    DrawStroke.THIN -> 1.dp
    DrawStroke.MEDIUM -> 2.dp
    DrawStroke.BOLD -> 4.dp
}.toPx()

/** Dashes as long as a few strokes are wide; dots are round caps on dashes of no length. */
private fun CacheDrawScope.dashOf(dash: DrawDash, width: Float): PathEffect? = when (dash) {
    DrawDash.SOLID -> null
    DrawDash.DASHED -> PathEffect.dashPathEffect(floatArrayOf(width * 4f + 2.dp.toPx(), width * 3f + 2.dp.toPx()))
    DrawDash.DOTTED -> PathEffect.dashPathEffect(floatArrayOf(0.01f, width * 2.5f + 1.dp.toPx()))
}

private fun CacheDrawScope.pathPainter(op: DrawOp.Path, units: Units, color: Color, style: DrawStyle): LayerPainter {
    val path = pathThrough(op.points.map(units::at), op.closed, op.smooth)
    if (style is Fill) return { alpha, _, _ -> drawPath(path, color, alpha) }
    val measure = PathMeasure().apply { setPath(path, false) }
    val part = Path()
    return { alpha, trim, _ ->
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
        { alpha, _, _ -> drawPoints(dots, PointMode.Points, color, r * 2, StrokeCap.Round, alpha = alpha) }
    } else {
        { alpha, _, _ -> dots.forEach { drawCircle(color, r, it, alpha, style) } }
    }

/**
 * Dots placed by the seed. Still ones are laid out once; drifting ones are worked out as they are
 * drawn, from arrays made here, so a frame makes no new objects.
 */
private fun CacheDrawScope.particlesPainter(op: DrawOp.Particles, units: Units, color: Color, style: DrawStyle): LayerPainter {
    val random = SplitMix64(op.seed.toLong())
    val count = op.count.toInt()
    val xs = FloatArray(count)
    val ys = FloatArray(count)
    for (i in 0 until count) {
        xs[i] = random.nextFloat()
        ys[i] = random.nextFloat()
    }
    val r = units.length(op.r)
    if (!op.drifts) return dotsPainter(List(count) { Offset(xs[it] * size.width, ys[it] * size.height) }, r, color, style)
    // Canvases a second, or dp a second for a dp layer.
    val speedX = units.width(op.dx)
    val speedY = units.height(op.dy)
    return { alpha, _, seconds ->
        val w = size.width
        val h = size.height
        // They leave the canvas whole before they come back on the other side.
        val spanX = w + 2 * r
        val spanY = h + 2 * r
        for (i in 0 until count) {
            val x = (xs[i] * w + speedX * seconds).mod(spanX.toDouble()).toFloat() - r
            val y = (ys[i] * h + speedY * seconds).mod(spanY.toDouble()).toFloat() - r
            drawCircle(color, r, Offset(x, y), alpha, style)
        }
    }
}

/** A square grid of dots, [columns] across, or [pitch] px apart with at most [columns] across. */
internal fun gridDots(columns: Int, size: Size, pitch: Float? = null): List<Offset> {
    if (columns <= 0 || size.isEmpty()) return emptyList()
    val finest = sqrt(size.width * size.height / MAX_GRID_DOTS)
    val step = max(pitch?.takeIf { it > 0f } ?: (size.width / columns), finest)
    val across = if (pitch != null && pitch > 0f) {
        min(columns, floor(size.width / step).toInt()).coerceAtLeast(1)
    } else {
        (size.width / step).roundToInt().coerceAtLeast(1)
    }
    val down = ceil(size.height / step).toInt()
    return List(across * down) { Offset((it % across + 0.5f) * step, (it / across + 0.5f) * step) }
}

/**
 * The ends of [count] lines along [angle], two by two, spread over all of [size]; or [pitch] px
 * apart about its centre, at most [count] of them.
 */
internal fun parallelLines(count: Int, angle: Double, size: Size, pitch: Float? = null): List<Offset> {
    if (count <= 0) return emptyList()
    val along = direction(angle)
    val across = Offset(-along.y, along.x)
    val span = abs(size.width * across.x) + abs(size.height * across.y)
    val n = if (pitch != null && pitch > 0f) min(count, ceil(span / pitch).toInt().coerceAtLeast(1)) else count
    val gap = if (pitch != null && pitch > 0f) pitch else span / n
    val half = along * (hypot(size.width, size.height) / 2f)
    return List(n) { size.center + across * (gap * (it - (n - 1) / 2f)) }.flatMap { listOf(it - half, it + half) }
}

private fun direction(angle: Double): Offset = (angle * PI / 180).let { Offset(cos(it).toFloat(), sin(it).toFloat()) }

private fun gradientBrush(op: DrawOp.Gradient, colors: Map<DrawColor, Color>, units: Units, size: Size): Brush {
    val stops = op.stops.sortedBy { it.at }
    val at = stops.map { it.at.toFloat().coerceIn(0f, 1f) }
    val inks = stops.map { stop -> colors.getValue(stop.color).let { it.copy(alpha = it.alpha * stop.alpha.toFloat().coerceIn(0f, 1f)) } }
    if (op.radial) {
        val center = op.center?.let(units::at) ?: size.center
        // Out to the farthest corner unless the script says how far.
        val reach = op.radius?.let(units::length) ?: listOf(Offset.Zero, Offset(size.width, 0f), Offset(0f, size.height), Offset(size.width, size.height))
            .maxOf { (it - center).getDistance() }
        return ShaderBrush(RadialGradientShader(center, reach.coerceAtLeast(1f), inks, at))
    }
    val from = op.from
    val to = op.to
    if (from != null && to != null) return ShaderBrush(LinearGradientShader(units.at(from), units.at(to), inks, at))
    val along = direction(op.angle)
    val half = along * ((abs(size.width * along.x) + abs(size.height * along.y)) / 2f)
    return ShaderBrush(LinearGradientShader(size.center - half, size.center + half, inks, at))
}
