package vitapmate.themes.cyberpunk

import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.toRect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.BadgeRole

/** Minor corner cut as a fraction of the major cut on asymmetric HUD frames. */
private const val ASYM_MINOR = 0.4f

/** How far a 45° chamfer moves along each axis when its edge is offset inward by 1px (√2 − 1). */
private const val CHAMFER_INSET = 0.414f

/** cos(45°): unit step along a chamfer edge or its normal. */
private const val DIAG = 0.7071f

internal const val ALPHA_EPS = 0.005f

internal fun majorCut(width: Float, height: Float, cutPx: Float): Float =
    cutPx.coerceIn(0f, (minOf(width, height) * 0.5f).coerceAtLeast(0f))

internal fun minorCut(major: Float, asymmetric: Boolean): Float = if (asymmetric) major * ASYM_MINOR else major

/**
 * Eight-point 45° chamfered rectangle. Asymmetric frames cut the top-right and bottom-left corners
 * deeper than the top-left and bottom-right, the signature HUD silhouette. [inset] offsets every
 * edge inward (cuts shrink with it) so a centred stroke of width `2 * inset` stays inside the bounds.
 */
fun cyberChamferPath(
    width: Float,
    height: Float,
    cutPx: Float,
    asymmetric: Boolean = false,
    inset: Float = 0f,
): Path {
    val w = width.coerceAtLeast(0f)
    val h = height.coerceAtLeast(0f)
    val major = majorCut(w, h, cutPx)
    val minor = minorCut(major, asymmetric)
    val big = (major - inset * CHAMFER_INSET).coerceAtLeast(0f)
    val small = (minor - inset * CHAMFER_INSET).coerceAtLeast(0f)
    val l = inset
    val t = inset
    val r = w - inset
    val b = h - inset
    return Path().apply {
        moveTo(l + small, t)
        lineTo(r - big, t)
        lineTo(r, t + big)
        lineTo(r, b - small)
        lineTo(r - small, b)
        lineTo(l + big, b)
        lineTo(l, b - big)
        lineTo(l, t + small)
        close()
    }
}

/** Parallelogram leaning right by [skew]: bottom edge starts at [x], top edge at `x + skew`. */
internal fun parallelogram(x: Float, y: Float, width: Float, height: Float, skew: Float): Path = Path().apply {
    moveTo(x + skew, y)
    lineTo(x + skew + width, y)
    lineTo(x + width, y + height)
    lineTo(x, y + height)
    close()
}

internal fun diamondPath(cx: Float, cy: Float, r: Float): Path = Path().apply {
    moveTo(cx, cy - r)
    lineTo(cx + r, cy)
    lineTo(cx, cy + r)
    lineTo(cx - r, cy)
    close()
}

/** Compose [Shape] backed by [cyberChamferPath]; used for HUD panels, buttons and icon badges. */
@Immutable
data class CyberChamferShape(val bevelDp: Dp, val asymmetric: Boolean = false) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val cut = with(density) { bevelDp.toPx() }
        if (cut < 0.5f) return Outline.Rectangle(size.toRect())
        return Outline.Generic(cyberChamferPath(size.width, size.height, cut, asymmetric))
    }
}

/** Regular-ish octagon readout for hero and metric badges; [cutFraction] of the short side per corner. */
@Immutable
data class CyberOctagonShape(val cutFraction: Float = 0.3f) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val cut = minOf(size.width, size.height) * cutFraction.coerceIn(0f, 0.5f)
        if (cut < 0.5f) return Outline.Rectangle(size.toRect())
        return Outline.Generic(cyberChamferPath(size.width, size.height, cut))
    }
}

internal fun cyberBadgeShape(role: BadgeRole, t: CyberTuning): Shape = when (role) {
    BadgeRole.Icon -> CyberChamferShape(t.cut(5f), asymmetric = true)
    BadgeRole.Hero, BadgeRole.Status, BadgeRole.Avatar, BadgeRole.Watermark -> CyberOctagonShape(octFraction(t.bevel))
}

/** Cut in px matching [cyberBadgeShape] so rims and reticles trace the clip exactly. */
internal fun DrawScope.badgeCutPx(role: BadgeRole, t: CyberTuning): Float =
    if (role == BadgeRole.Icon) t.cut(5f).toPx() else size.minDimension * octFraction(t.bevel)

/** Two soft wide strokes under a frame edge: a cheap neon bloom without blur. */
internal fun DrawScope.drawNeonHalo(path: Path, color: Color, rimPx: Float, glow: Float) {
    if (glow <= 0.01f || color.alpha <= ALPHA_EPS || rimPx <= 0f) return
    drawPath(path, color.copy(alpha = color.alpha * 0.10f * glow), style = Stroke(width = rimPx * 7f, join = StrokeJoin.Miter))
    drawPath(path, color.copy(alpha = color.alpha * 0.22f * glow), style = Stroke(width = rimPx * 3.2f, join = StrokeJoin.Miter))
}

/**
 * Full HUD frame at the origin: neon bloom, chamfered body, top sheen, crisp inset rim and the
 * top-left / bottom-right L-bracket corner ticks. Shared by [hudFrame] and Canvas-drawn controls.
 */
internal fun DrawScope.drawHudFrame(
    w: Float,
    h: Float,
    fill: Color,
    rim: Color,
    cutPx: Float,
    asymmetric: Boolean,
    rimPx: Float,
    glow: Float,
    tickA: Color = Color.Transparent,
    tickB: Color = Color.Transparent,
    tickLenPx: Float = 0f,
    sheen: Color = Color.Transparent,
) {
    if (w < 1f || h < 1f) return
    val body = cyberChamferPath(w, h, cutPx, asymmetric)
    // Bloom first so an opaque body hides its inner half and the glow only spills outward.
    drawNeonHalo(body, rim, rimPx, glow)
    if (fill.alpha > ALPHA_EPS) drawPath(body, fill)
    if (sheen.alpha > ALPHA_EPS) {
        drawPath(body, Brush.verticalGradient(listOf(sheen, Color.Transparent), startY = 0f, endY = h * 0.65f))
    }
    if (rim.alpha > ALPHA_EPS && rimPx > 0f) {
        drawPath(
            cyberChamferPath(w, h, cutPx, asymmetric, rimPx / 2f),
            rim,
            style = Stroke(width = rimPx, join = StrokeJoin.Miter),
        )
    }
    if (tickLenPx > 0f) {
        drawHudTicks(w, h, cutPx, asymmetric, tickLenPx, maxOf(rimPx, 1f) * 2f, tickA, tickB, glow)
    }
}

/** Glowing L-brackets that wrap the top-left and bottom-right chamfers. */
internal fun DrawScope.drawHudTicks(
    w: Float,
    h: Float,
    cutPx: Float,
    asymmetric: Boolean,
    lenPx: Float,
    widthPx: Float,
    topLeft: Color,
    bottomRight: Color,
    glow: Float,
) {
    val minor = minorCut(majorCut(w, h, cutPx), asymmetric)
    val i = widthPx / 2f
    val c = (minor - i * CHAMFER_INSET).coerceAtLeast(0f)
    val len = lenPx.coerceAtMost(minOf(w, h) * 0.4f)
    if (len <= 0f) return
    if (topLeft.alpha > ALPHA_EPS) {
        val p = Path().apply {
            moveTo(i, i + c + len)
            lineTo(i, i + c)
            lineTo(i + c, i)
            lineTo(i + c + len, i)
        }
        drawTick(p, topLeft, widthPx, glow)
    }
    if (bottomRight.alpha > ALPHA_EPS) {
        val p = Path().apply {
            moveTo(w - i, h - i - c - len)
            lineTo(w - i, h - i - c)
            lineTo(w - i - c, h - i)
            lineTo(w - i - c - len, h - i)
        }
        drawTick(p, bottomRight, widthPx, glow)
    }
}

private fun DrawScope.drawTick(path: Path, color: Color, widthPx: Float, glow: Float) {
    if (glow > 0.01f) {
        drawPath(
            path,
            color.copy(alpha = color.alpha * 0.28f * glow),
            style = Stroke(width = widthPx * 3.2f, cap = StrokeCap.Butt, join = StrokeJoin.Miter),
        )
    }
    drawPath(path, color, style = Stroke(width = widthPx, cap = StrokeCap.Butt, join = StrokeJoin.Miter))
}

/**
 * Inner targeting reticles: a short stroke parallel to each chamfer, [gap] px inside it. Top-left
 * and bottom-right take the two accent colours; the other corners echo [first] faintly.
 */
internal fun DrawScope.drawChamferReticles(
    w: Float,
    h: Float,
    cut: Float,
    gap: Float,
    first: Color,
    second: Color,
    widthPx: Float,
) {
    if (cut < 6f) return
    val len = cut * 0.55f
    val faint = first.copy(alpha = first.alpha * 0.35f)
    reticle(0f, 0f, 1f, 1f, cut, gap, len, first, widthPx)
    reticle(w, h, -1f, -1f, cut, gap, len, second, widthPx)
    reticle(w, 0f, -1f, 1f, cut, gap, len, faint, widthPx)
    reticle(0f, h, 1f, -1f, cut, gap, len, faint, widthPx)
}

private fun DrawScope.reticle(
    cornerX: Float,
    cornerY: Float,
    sx: Float,
    sy: Float,
    cut: Float,
    gap: Float,
    len: Float,
    color: Color,
    widthPx: Float,
) {
    if (color.alpha <= ALPHA_EPS) return
    val mx = cornerX + sx * (cut / 2f + gap * DIAG)
    val my = cornerY + sy * (cut / 2f + gap * DIAG)
    val dx = sx * DIAG * len / 2f
    val dy = -sy * DIAG * len / 2f
    drawLine(color, Offset(mx - dx, my - dy), Offset(mx + dx, my + dy), widthPx, StrokeCap.Butt)
}

/** Draws [drawHudFrame] behind the element; the bloom may spill a few dp past its bounds. */
internal fun Modifier.hudFrame(
    fill: Color,
    rim: Color,
    cut: Dp,
    asymmetric: Boolean = false,
    rimWidth: Dp = 1.dp,
    glow: Float = 0f,
    tickA: Color = Color.Transparent,
    tickB: Color = Color.Transparent,
    tickLen: Dp = 0.dp,
    sheen: Color = Color.Transparent,
): Modifier = drawBehind {
    drawHudFrame(
        w = size.width,
        h = size.height,
        fill = fill,
        rim = rim,
        cutPx = cut.toPx(),
        asymmetric = asymmetric,
        rimPx = rimWidth.toPx(),
        glow = glow,
        tickA = tickA,
        tickB = tickB,
        tickLenPx = tickLen.toPx(),
        sheen = sheen,
    )
}
