package vitapmate.themes.retropixel

import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlin.math.floor
import kotlin.math.roundToInt

internal fun clampNotchStep(width: Float, height: Float, stepPx: Float): Float {
    val maxStep = floor((minOf(width, height) / 3f) - 0.01f).coerceAtLeast(0f)
    return stepPx.coerceIn(0f, maxStep)
}

internal fun clampOctagonStep(width: Float, height: Float, stepPx: Float): Float {
    val maxStep = floor(minOf(width, height) / 5f).coerceAtLeast(0f)
    return stepPx.coerceIn(0f, maxStep)
}

/**
 * Builds a crisp 12-vertex stepped pixel-notched rectangle [Path] with missing square corners of
 * size [stepPx]. Falls back to a sharp rectangle when [stepPx] is smaller than half a pixel.
 */
fun pixelBevelPath(width: Float, height: Float, stepPx: Float): Path {
    val w = width.coerceAtLeast(0f)
    val h = height.coerceAtLeast(0f)
    val s = clampNotchStep(w, h, stepPx)
    return Path().apply {
        if (s < 0.5f) {
            moveTo(0f, 0f)
            lineTo(w, 0f)
            lineTo(w, h)
            lineTo(0f, h)
            close()
        } else {
            moveTo(s, 0f)
            lineTo(w - s, 0f)
            lineTo(w - s, s)
            lineTo(w, s)
            lineTo(w, h - s)
            lineTo(w - s, h - s)
            lineTo(w - s, h)
            lineTo(s, h)
            lineTo(s, h - s)
            lineTo(0f, h - s)
            lineTo(0f, s)
            lineTo(s, s)
            close()
        }
    }
}

/**
 * Builds a crisp 20-vertex authentic 8-bit double-notch pixel octagon/shield [Path] with two
 * discrete pixel steps per corner. Falls back to a sharp rectangle when [stepPx] is smaller than 1px.
 */
fun pixelOctagonPath(width: Float, height: Float, stepPx: Float): Path {
    val w = width.coerceAtLeast(0f)
    val h = height.coerceAtLeast(0f)
    val s = clampOctagonStep(w, h, stepPx)
    return Path().apply {
        if (s < 1f) {
            moveTo(0f, 0f)
            lineTo(w, 0f)
            lineTo(w, h)
            lineTo(0f, h)
            close()
        } else {
            val s2 = s * 2f
            moveTo(s2, 0f)
            lineTo(w - s2, 0f)
            lineTo(w - s2, s)
            lineTo(w - s, s)
            lineTo(w - s, s2)
            lineTo(w, s2)
            lineTo(w, h - s2)
            lineTo(w - s, h - s2)
            lineTo(w - s, h - s)
            lineTo(w - s2, h - s)
            lineTo(w - s2, h)
            lineTo(s2, h)
            lineTo(s2, h - s)
            lineTo(s, h - s)
            lineTo(s, h - s2)
            lineTo(0f, h - s2)
            lineTo(0f, s2)
            lineTo(s, s2)
            lineTo(s, s)
            lineTo(s2, s)
            close()
        }
    }
}

/** Compose [Shape] backed by [pixelBevelPath] for stepped pixel-art clipping at any size. */
@Immutable
data class PixelNotchShape(val stepDp: Dp) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val rawStep = with(density) { stepDp.toPx() }.roundToInt().toFloat()
        val stepPx = clampNotchStep(size.width, size.height, rawStep)
        return Outline.Generic(pixelBevelPath(size.width, size.height, stepPx))
    }
}

/** Compose [Shape] backed by [pixelOctagonPath] for 8-bit double-stepped hero/status badges. */
@Immutable
data class PixelOctagonShape(val stepDp: Dp = 6.dp) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val rawStep = with(density) { stepDp.toPx() }.roundToInt().toFloat()
        val stepPx = clampOctagonStep(size.width, size.height, rawStep)
        return Outline.Generic(pixelOctagonPath(size.width, size.height, stepPx))
    }
}

/**
 * Draws an authentic 8/16-bit pixel frame behind the composable:
 * 1. Hard zero-blur offset drop shadow (collapses when [pressed] is true).
 * 2. Stepped pixel-notched body fill.
 * 3. Crisp inner top-left highlight bevel and bottom-right shade bevel (inverts when [pressed]).
 * 4. Axis-aligned crisp pixel border segments following the stepped notch contour.
 */
fun Modifier.pixelFrame(
    fill: Color,
    borderColor: Color,
    shadowColor: Color,
    highlightColor: Color,
    stepDp: Dp = 3.dp,
    borderDp: Dp = 2.dp,
    shadowOffsetDp: Dp = 3.dp,
    pressed: Boolean = false,
    shadeColor: Color = Color.Unspecified,
    bevelStrength: Float = 0.7f,
): Modifier = drawBehind {
    drawPixelFrame(
        width = size.width,
        height = size.height,
        fill = fill,
        borderColor = borderColor,
        shadowColor = shadowColor,
        highlightColor = highlightColor,
        stepPx = stepDp.toPx(),
        borderPx = borderDp.toPx(),
        shadowOffsetPx = shadowOffsetDp.toPx(),
        pressed = pressed,
        shadeColor = shadeColor,
        bevelStrength = bevelStrength,
    )
}

/**
 * Draws an authentic 8/16-bit pixel badge frame (either single-notched square or double-notched
 * pixel octagon):
 * - Hard zero-blur offset drop shadow, stepped body fill, and inner bevel draw behind content.
 * - Crisp axis-aligned pixel border draws above content so clipped photos/icons sit cleanly inside.
 */
internal fun Modifier.pixelBadgeFrame(
    fill: Color,
    borderColor: Color,
    shadowColor: Color,
    highlightColor: Color,
    stepDp: Dp,
    borderDp: Dp,
    shadowOffsetDp: Dp,
    octagon: Boolean,
    shadeColor: Color = Color.Unspecified,
    bevelStrength: Float = 0.7f,
): Modifier = drawWithContent {
    val stepPx = stepDp.toPx()
    val borderPx = borderDp.toPx()
    val shadowPx = shadowOffsetDp.toPx()
    if (octagon) {
        drawPixelOctagonBody(
            width = size.width,
            height = size.height,
            fill = fill,
            shadowColor = shadowColor,
            highlightColor = highlightColor,
            stepPx = stepPx,
            borderPx = borderPx,
            shadowOffsetPx = shadowPx,
            shadeColor = shadeColor,
            bevelStrength = bevelStrength,
        )
    } else {
        drawPixelFrameBody(
            width = size.width,
            height = size.height,
            fill = fill,
            shadowColor = shadowColor,
            highlightColor = highlightColor,
            stepPx = stepPx,
            borderPx = borderPx,
            shadowOffsetPx = shadowPx,
            pressed = false,
            shadeColor = shadeColor,
            bevelStrength = bevelStrength,
        )
    }
    drawContent()
    if (octagon) {
        drawPixelOctagonBorder(
            width = size.width,
            height = size.height,
            borderColor = borderColor,
            stepPx = stepPx,
            borderPx = borderPx,
        )
    } else {
        drawPixelFrameBorder(
            width = size.width,
            height = size.height,
            borderColor = borderColor,
            stepPx = stepPx,
            borderPx = borderPx,
        )
    }
}

/**
 * Low-level [DrawScope] renderer for a stepped pixel frame at `(0, 0)` of size `[width] x [height]`.
 * Reusable both by [Modifier.pixelFrame] and custom Canvas controls (switches, sliders, dock indicator).
 */
internal fun DrawScope.drawPixelFrame(
    width: Float,
    height: Float,
    fill: Color,
    borderColor: Color,
    shadowColor: Color,
    highlightColor: Color,
    stepPx: Float,
    borderPx: Float,
    shadowOffsetPx: Float,
    pressed: Boolean = false,
    shadeColor: Color = Color.Unspecified,
    bevelStrength: Float = 0.7f,
) {
    drawPixelFrameBody(
        width = width,
        height = height,
        fill = fill,
        shadowColor = shadowColor,
        highlightColor = highlightColor,
        stepPx = stepPx,
        borderPx = borderPx,
        shadowOffsetPx = shadowOffsetPx,
        pressed = pressed,
        shadeColor = shadeColor,
        bevelStrength = bevelStrength,
    )
    drawPixelFrameBorder(
        width = width,
        height = height,
        borderColor = borderColor,
        stepPx = stepPx,
        borderPx = borderPx,
    )
}

private fun DrawScope.drawPixelFrameBody(
    width: Float,
    height: Float,
    fill: Color,
    shadowColor: Color,
    highlightColor: Color,
    stepPx: Float,
    borderPx: Float,
    shadowOffsetPx: Float,
    pressed: Boolean,
    shadeColor: Color,
    bevelStrength: Float,
) {
    val w = width.coerceAtLeast(0f)
    val h = height.coerceAtLeast(0f)
    if (w < 1f || h < 1f) return

    val s = clampNotchStep(w, h, stepPx.roundToInt().toFloat())
    val b = borderPx.roundToInt().toFloat().coerceIn(0f, minOf(w, h) * 0.25f)
    val sh = if (pressed) 0f else shadowOffsetPx.roundToInt().toFloat().coerceAtLeast(0f)
    val bodyPath = pixelBevelPath(w, h, s)

    // 1. Hard zero-blur offset drop shadow.
    if (sh > 0f && shadowColor.alpha > 0.005f) {
        translate(left = sh, top = sh) {
            drawPath(path = bodyPath, color = shadowColor)
        }
    }

    // 2. Stepped pixel body fill.
    if (fill.alpha > 0.005f) {
        drawPath(path = bodyPath, color = fill)
    }

    // 3. Crisp inner bevel bars (top-left highlight, bottom-right shade; inverted when pressed).
    val clampedBevel = bevelStrength.coerceIn(0f, 1f)
    val bv = if (clampedBevel > 0.04f && fill.alpha > 0.05f) {
        (maxOf(b, 1.5f) * clampedBevel).roundToInt().toFloat().coerceAtLeast(1f)
    } else {
        0f
    }
    val inset = s + b
    if (bv > 0f && w > inset * 2f + bv && h > inset * 2f + bv) {
        val resolvedShade = if (shadeColor != Color.Unspecified) {
            shadeColor
        } else {
            Color.Black.copy(alpha = (0.22f * clampedBevel).coerceIn(0f, 0.35f))
        }
        val tlColor = if (pressed) resolvedShade else highlightColor.copy(alpha = (highlightColor.alpha * (0.45f + 0.55f * clampedBevel)).coerceIn(0f, 1f))
        val brColor = if (pressed) highlightColor.copy(alpha = (highlightColor.alpha * 0.35f * clampedBevel).coerceIn(0f, 1f)) else resolvedShade

        // Top & left highlight strips.
        if (tlColor.alpha > 0.005f) {
            drawRect(color = tlColor, topLeft = Offset(inset, b), size = Size(w - inset * 2f, bv))
            drawRect(color = tlColor, topLeft = Offset(b, inset), size = Size(bv, h - inset * 2f))
            if (s >= 1f) {
                drawRect(color = tlColor, topLeft = Offset(inset, inset), size = Size(bv, bv))
            }
        }

        // Bottom & right shade strips.
        if (brColor.alpha > 0.005f) {
            drawRect(color = brColor, topLeft = Offset(inset, h - b - bv), size = Size(w - inset * 2f, bv))
            drawRect(color = brColor, topLeft = Offset(w - b - bv, inset), size = Size(bv, h - inset * 2f))
            if (s >= 1f) {
                drawRect(color = brColor, topLeft = Offset(w - inset - bv, h - inset - bv), size = Size(bv, bv))
            }
        }
    }
}

private fun DrawScope.drawPixelFrameBorder(
    width: Float,
    height: Float,
    borderColor: Color,
    stepPx: Float,
    borderPx: Float,
) {
    val w = width.coerceAtLeast(0f)
    val h = height.coerceAtLeast(0f)
    if (w < 1f || h < 1f || borderColor.alpha <= 0.005f) return

    val s = clampNotchStep(w, h, stepPx.roundToInt().toFloat())
    val b = borderPx.roundToInt().toFloat().coerceIn(0f, minOf(w, h) * 0.25f)
    if (b < 1f) return

    // Cardinal edges.
    if (w > s * 2f) {
        drawRect(color = borderColor, topLeft = Offset(s, 0f), size = Size(w - s * 2f, b))
        drawRect(color = borderColor, topLeft = Offset(s, h - b), size = Size(w - s * 2f, b))
    }
    if (h > s * 2f) {
        drawRect(color = borderColor, topLeft = Offset(0f, s), size = Size(b, h - s * 2f))
        drawRect(color = borderColor, topLeft = Offset(w - b, s), size = Size(b, h - s * 2f))
    }

    // Stepped inner corner risers/shelves so notched corners seal cleanly with zero anti-aliasing.
    if (s >= 1f) {
        val leg = s + b
        drawRect(color = borderColor, topLeft = Offset(s, 0f), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(0f, s), size = Size(leg, b))
        drawRect(color = borderColor, topLeft = Offset(w - s - b, 0f), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(w - leg, s), size = Size(leg, b))
        drawRect(color = borderColor, topLeft = Offset(w - s - b, h - leg), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(w - leg, h - s - b), size = Size(leg, b))
        drawRect(color = borderColor, topLeft = Offset(s, h - leg), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(0f, h - s - b), size = Size(leg, b))
    }
}

private fun DrawScope.drawPixelOctagonBody(
    width: Float,
    height: Float,
    fill: Color,
    shadowColor: Color,
    highlightColor: Color,
    stepPx: Float,
    borderPx: Float,
    shadowOffsetPx: Float,
    shadeColor: Color,
    bevelStrength: Float,
) {
    val w = width.coerceAtLeast(0f)
    val h = height.coerceAtLeast(0f)
    if (w < 1f || h < 1f) return

    val s = clampOctagonStep(w, h, stepPx.roundToInt().toFloat())
    val s2 = s * 2f
    val b = borderPx.roundToInt().toFloat().coerceIn(0f, minOf(w, h) * 0.2f)
    val sh = shadowOffsetPx.roundToInt().toFloat().coerceAtLeast(0f)
    val bodyPath = pixelOctagonPath(w, h, s)

    // 1. Hard zero-blur offset drop shadow.
    if (sh > 0f && shadowColor.alpha > 0.005f) {
        translate(left = sh, top = sh) {
            drawPath(path = bodyPath, color = shadowColor)
        }
    }

    // 2. Stepped pixel octagon fill.
    if (fill.alpha > 0.005f) {
        drawPath(path = bodyPath, color = fill)
    }

    // 3. Disjoint stepped inner bevel along the octagon contour.
    val clampedBevel = bevelStrength.coerceIn(0f, 1f)
    val bv = if (clampedBevel > 0.04f && fill.alpha > 0.05f) {
        (maxOf(b, 1.5f) * clampedBevel).roundToInt().toFloat().coerceAtLeast(1f)
    } else {
        0f
    }
    val inset = s2 + b
    val midW = w - inset * 2f
    val midH = h - inset * 2f
    if (bv > 0f && midW > bv && midH > bv) {
        val resolvedShade = if (shadeColor != Color.Unspecified) {
            shadeColor
        } else {
            Color.Black.copy(alpha = (0.22f * clampedBevel).coerceIn(0f, 0.35f))
        }
        val tlColor = highlightColor.copy(alpha = (highlightColor.alpha * (0.45f + 0.55f * clampedBevel)).coerceIn(0f, 1f))
        if (tlColor.alpha > 0.005f) {
            drawRect(color = tlColor, topLeft = Offset(inset, b), size = Size(midW, bv))
            if (s >= bv) {
                drawRect(color = tlColor, topLeft = Offset(inset, b + bv), size = Size(bv, s))
                drawRect(color = tlColor, topLeft = Offset(s + b, s + b), size = Size(s, bv))
                drawRect(color = tlColor, topLeft = Offset(s + b, s + b + bv), size = Size(bv, s))
                drawRect(color = tlColor, topLeft = Offset(b, inset), size = Size(s, bv))
                drawRect(color = tlColor, topLeft = Offset(b, inset + bv), size = Size(bv, midH - bv))
            } else {
                drawRect(color = tlColor, topLeft = Offset(b, inset), size = Size(bv, midH))
            }
        }
        if (resolvedShade.alpha > 0.005f) {
            drawRect(color = resolvedShade, topLeft = Offset(inset, h - b - bv), size = Size(midW, bv))
            if (s >= bv) {
                drawRect(color = resolvedShade, topLeft = Offset(w - inset - bv, h - s - b - bv), size = Size(bv, s))
                drawRect(color = resolvedShade, topLeft = Offset(w - inset, h - s - b - bv), size = Size(s, bv))
                drawRect(color = resolvedShade, topLeft = Offset(w - s - b - bv, h - inset - bv), size = Size(bv, s))
                drawRect(color = resolvedShade, topLeft = Offset(w - s - b, h - inset - bv), size = Size(s, bv))
                drawRect(color = resolvedShade, topLeft = Offset(w - b - bv, inset), size = Size(bv, midH - bv))
            } else {
                drawRect(color = resolvedShade, topLeft = Offset(w - b - bv, inset), size = Size(bv, midH))
            }
        }
    }
}

private fun DrawScope.drawPixelOctagonBorder(
    width: Float,
    height: Float,
    borderColor: Color,
    stepPx: Float,
    borderPx: Float,
) {
    val w = width.coerceAtLeast(0f)
    val h = height.coerceAtLeast(0f)
    if (w < 1f || h < 1f || borderColor.alpha <= 0.005f) return

    val s = clampOctagonStep(w, h, stepPx.roundToInt().toFloat())
    val s2 = s * 2f
    val b = borderPx.roundToInt().toFloat().coerceIn(0f, minOf(w, h) * 0.2f)
    if (b < 1f) return

    // Cardinal edges.
    if (w > s2 * 2f) {
        drawRect(color = borderColor, topLeft = Offset(s2, 0f), size = Size(w - s2 * 2f, b))
        drawRect(color = borderColor, topLeft = Offset(s2, h - b), size = Size(w - s2 * 2f, b))
    }
    if (h > s2 * 2f) {
        drawRect(color = borderColor, topLeft = Offset(0f, s2), size = Size(b, h - s2 * 2f))
        drawRect(color = borderColor, topLeft = Offset(w - b, s2), size = Size(b, h - s2 * 2f))
    }

    // Double-stepped corner stairs sealing all 4 corners with zero anti-aliasing.
    if (s >= 1f) {
        val leg = s + b
        // Top-left.
        drawRect(color = borderColor, topLeft = Offset(s2, 0f), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(s, s), size = Size(leg, b))
        drawRect(color = borderColor, topLeft = Offset(s, s), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(0f, s2), size = Size(leg, b))
        // Top-right.
        drawRect(color = borderColor, topLeft = Offset(w - s2 - b, 0f), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(w - s - leg, s), size = Size(leg, b))
        drawRect(color = borderColor, topLeft = Offset(w - s - b, s), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(w - leg, s2), size = Size(leg, b))
        // Bottom-right.
        drawRect(color = borderColor, topLeft = Offset(w - s2 - b, h - leg), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(w - s - leg, h - s - b), size = Size(leg, b))
        drawRect(color = borderColor, topLeft = Offset(w - s - b, h - s - leg), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(w - leg, h - s2 - b), size = Size(leg, b))
        // Bottom-left.
        drawRect(color = borderColor, topLeft = Offset(s2, h - leg), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(s, h - s - b), size = Size(leg, b))
        drawRect(color = borderColor, topLeft = Offset(s, h - s - leg), size = Size(b, leg))
        drawRect(color = borderColor, topLeft = Offset(0f, h - s2 - b), size = Size(leg, b))
    }
}
