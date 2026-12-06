package vitapmate.themes.liquidglass

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.sin

/**
 * Icon seated inside the glass: a soft halo plus an upper-left specular glint clipped to the
 * glyph. Full-alpha tints read as active (tile icons, the selected nav icon) and get the full
 * halo; translucent inactive tints keep only a whisper of it.
 */
@Composable
internal fun GlassThemedIcon(icon: ImageVector, contentDescription: String?, modifier: Modifier, tint: Color) {
    val dark = MaterialTheme.colorScheme.surface.luminance() < 0.5f
    val rim = rememberLiquidGlassParams().rim.coerceIn(0.2f, 1.2f)
    val strength = (if (tint.alpha >= 0.95f) 1f else 0.3f) * rim
    // Dark glyphs would smear a grey cloud; lift them toward white so the halo stays clear.
    val haloColor = if (tint.luminance() > 0.5f) tint else lerp(tint, Color.White, 0.72f)
    Icon(
        imageVector = icon,
        contentDescription = contentDescription,
        modifier = modifier
            .drawBehind { drawIconHalo(haloColor.copy(alpha = 1f), dark, strength) }
            .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
            .drawWithContent {
                drawContent()
                drawIconGlint(dark, strength)
            },
        tint = tint,
    )
}

private fun DrawScope.drawIconHalo(color: Color, dark: Boolean, strength: Float) {
    if (strength < 0.02f || size.minDimension <= 1f) return
    val radius = size.minDimension * 0.82f
    val bloom = ((if (dark) 0.20f else 0.16f) * strength).coerceIn(0f, 0.24f)
    drawCircle(
        brush = Brush.radialGradient(
            colorStops = arrayOf(
                0.0f to color.copy(alpha = bloom),
                0.5f to color.copy(alpha = bloom * 0.4f),
                1.0f to Color.Transparent,
            ),
            center = center,
            radius = radius,
        ),
        radius = radius,
        center = center,
    )
    val keyCenter = Offset(center.x - size.width * 0.14f, center.y - size.height * 0.16f)
    val keyRadius = radius * 0.6f
    val key = ((if (dark) 0.14f else 0.50f) * strength).coerceIn(0f, 0.55f)
    drawCircle(
        brush = Brush.radialGradient(
            colors = listOf(Color.White.copy(alpha = key), Color.Transparent),
            center = keyCenter,
            radius = keyRadius,
        ),
        radius = keyRadius,
        center = keyCenter,
    )
}

private fun DrawScope.drawIconGlint(dark: Boolean, strength: Float) {
    val alpha = ((if (dark) 0.28f else 0.32f) * strength).coerceIn(0f, 0.34f)
    if (alpha < 0.01f) return
    drawRect(
        brush = Brush.linearGradient(
            colorStops = arrayOf(
                0.0f to Color.White.copy(alpha = alpha),
                0.4f to Color.White.copy(alpha = alpha * 0.22f),
                0.6f to Color.Transparent,
            ),
            start = Offset.Zero,
            end = Offset(size.width, size.height),
        ),
        blendMode = BlendMode.SrcAtop,
    )
}

/**
 * Frosted top-bar edge: a specular hairline brightest just left of center that fades to nothing
 * at both ends, over a faint shadow line that gives the glass slab its thickness.
 */
@Composable
internal fun GlassTopBarHairline(modifier: Modifier) {
    val dark = MaterialTheme.colorScheme.surface.luminance() < 0.5f
    val rim = rememberLiquidGlassParams().rim.coerceIn(0f, 1.2f)
    val peak = ((if (dark) 0.30f else 0.92f) * rim).coerceIn(0f, 0.95f)
    val shade = if (dark) Color.Black.copy(alpha = 0.32f) else Color.Black.copy(alpha = 0.06f)
    Canvas(modifier.fillMaxWidth().height(2.dp)) {
        if (size.width <= 4f) return@Canvas
        val line = (0.75.dp.toPx()).coerceAtLeast(1f)
        val falloff = { color: Color, a: Float ->
            Brush.horizontalGradient(
                colorStops = arrayOf(
                    0.0f to Color.Transparent,
                    0.14f to color.copy(alpha = a * 0.3f),
                    0.38f to color.copy(alpha = a),
                    0.62f to color.copy(alpha = a * 0.55f),
                    0.86f to color.copy(alpha = a * 0.16f),
                    1.0f to Color.Transparent,
                ),
            )
        }
        drawRect(brush = falloff(Color.White, peak), size = Size(size.width, line))
        drawRect(
            brush = falloff(shade.copy(alpha = 1f), shade.alpha),
            topLeft = Offset(0f, line),
            size = Size(size.width, line),
        )
    }
}

/**
 * Jewel interior for badges: a restrained key highlight and crescent kept to the upper-left so
 * centered text stays legible, a lower-right caustic focus in the fill's own light, and (for bold
 * fills) a soft lower inner shadow that gives the lens depth.
 */
internal fun DrawScope.drawJewelInterior(tint: Color, solid: Boolean, dark: Boolean, rim: Float) {
    val w = size.width
    val h = size.height
    if (w <= 2f || h <= 2f) return
    val minDim = size.minDimension
    if (solid) {
        drawRect(
            brush = Brush.radialGradient(
                colorStops = arrayOf(
                    0.0f to Color.Transparent,
                    0.7f to Color.Transparent,
                    1.0f to Color.Black.copy(alpha = if (dark) 0.20f else 0.14f),
                ),
                center = Offset(w * 0.5f, h * 0.36f),
                radius = maxOf(w, h) * 0.72f,
            ),
        )
    }
    drawRect(
        brush = Brush.radialGradient(
            colorStops = arrayOf(
                0.0f to Color.White.copy(alpha = ((if (dark) 0.26f else 0.40f) * rim).coerceIn(0f, 0.48f)),
                0.45f to Color.White.copy(alpha = ((if (dark) 0.07f else 0.12f) * rim).coerceIn(0f, 0.18f)),
                1.0f to Color.Transparent,
            ),
            center = Offset(w * 0.24f, h * 0.18f),
            radius = minDim * 0.5f,
        ),
    )
    drawOval(
        brush = Brush.verticalGradient(
            colors = listOf(
                Color.White.copy(alpha = ((if (dark) 0.22f else 0.36f) * rim).coerceIn(0f, 0.44f)),
                Color.Transparent,
            ),
            startY = h * 0.05f,
            endY = h * 0.32f,
        ),
        topLeft = Offset(w * 0.16f, h * 0.05f),
        size = Size(w * 0.68f, h * 0.27f),
    )
    val causticColor = if (tint.alpha > 0.01f) lerp(tint.copy(alpha = 1f), Color.White, 0.6f) else Color.White
    drawRect(
        brush = Brush.radialGradient(
            colors = listOf(
                causticColor.copy(alpha = ((if (dark) 0.18f else 0.30f) * rim).coerceIn(0f, 0.38f)),
                Color.Transparent,
            ),
            center = Offset(w * 0.72f, h * 0.84f),
            radius = minDim * 0.42f,
        ),
    )
}

/**
 * Surface-tension bridge between the action pill and its droplet. Ends match the pill and the
 * shrinking droplet, the neck fattens along a sine bell as the two merge, and a specular
 * hairline rides the upper meniscus.
 */
internal fun DrawScope.drawLiquidBridge(tint: Color, tintAlpha: Float, dropHalf: Float, merge: Float, rim: Float) {
    val w = size.width
    val h = size.height
    if (w <= 1f || h <= 1f) return
    val surge = sin(PI.toFloat() * merge.coerceIn(0f, 1f))
    val cy = h * 0.5f
    val leftHalf = h * 0.44f
    val rightHalf = minOf(h * 0.44f, dropHalf * 0.92f).coerceAtLeast(h * 0.12f)
    val neckHalf = h * (0.13f + 0.27f * surge)
    val upper = Path().apply {
        moveTo(0f, cy - leftHalf)
        cubicTo(w * 0.36f, cy - neckHalf, w * 0.64f, cy - neckHalf, w, cy - rightHalf)
    }
    val body = Path().apply {
        moveTo(0f, cy - leftHalf)
        cubicTo(w * 0.36f, cy - neckHalf, w * 0.64f, cy - neckHalf, w, cy - rightHalf)
        lineTo(w, cy + rightHalf)
        cubicTo(w * 0.64f, cy + neckHalf, w * 0.36f, cy + neckHalf, 0f, cy + leftHalf)
        close()
    }
    val fade = 1f - smoothFade(merge, 0.7f, 1f)
    drawPath(body, color = tint.copy(alpha = (tintAlpha * fade).coerceIn(0f, 0.92f)))
    drawPath(
        body,
        brush = Brush.verticalGradient(
            colorStops = arrayOf(
                0.0f to Color.White.copy(alpha = (0.30f * rim * fade).coerceIn(0f, 0.42f)),
                0.5f to Color.Transparent,
                1.0f to Color.Black.copy(alpha = 0.06f * fade),
            ),
        ),
    )
    drawPath(
        upper,
        color = Color.White.copy(alpha = (0.55f * rim * fade).coerceIn(0f, 0.7f)),
        style = Stroke(width = 0.9.dp.toPx()),
    )
}

private fun smoothFade(x: Float, from: Float, to: Float): Float {
    val t = ((x - from) / (to - from)).coerceIn(0f, 1f)
    return t * t * (3f - 2f * t)
}
