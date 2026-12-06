package vitapmate.themes.liquidglass

import android.graphics.RenderEffect as AndroidRenderEffect
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.RenderEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.BackdropState
import vitapmate.ui.system.LocalBackdrop
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.ThemeParam
import kotlin.math.min

const val LIQUID_GLASS_ID = "liquid_glass"

const val PARAM_GLASS_BLUR = "glass.blur"
const val PARAM_GLASS_REFRACTION = "glass.refraction"
const val PARAM_GLASS_DISPERSION = "glass.dispersion"
const val PARAM_GLASS_TINT = "glass.tint"
const val PARAM_GLASS_RIM = "glass.rim"

val LiquidGlassThemeParams: List<ThemeParam> = listOf(
    ThemeParam(PARAM_GLASS_BLUR, "Glass blur", 0.55f, 0f, 1f),
    ThemeParam(PARAM_GLASS_REFRACTION, "Lens refraction", 0.65f, 0f, 1f),
    ThemeParam(PARAM_GLASS_DISPERSION, "Chromatic dispersion", 0.45f, 0f, 1f),
    ThemeParam(PARAM_GLASS_TINT, "Frost tint", 0.28f, 0f, 1f),
    ThemeParam(PARAM_GLASS_RIM, "Specular rim", 0.75f, 0f, 1f),
)

@Immutable
data class LiquidGlassParams(
    val blur: Float,
    val refraction: Float,
    val dispersion: Float,
    val tint: Float,
    val rim: Float,
)

@Composable
fun rememberLiquidGlassParams(): LiquidGlassParams {
    val design = LocalDesign.current
    return LiquidGlassParams(
        blur = design.param(PARAM_GLASS_BLUR, 0.55f, 0f, 1f),
        refraction = design.param(PARAM_GLASS_REFRACTION, 0.65f, 0f, 1f),
        dispersion = design.param(PARAM_GLASS_DISPERSION, 0.45f, 0f, 1f),
        tint = design.param(PARAM_GLASS_TINT, 0.28f, 0f, 1f),
        rim = design.param(PARAM_GLASS_RIM, 0.75f, 0f, 1f),
    )
}

/**
 * AGSL optical lens shader (API 33+): rounded-box SDF dome refraction with a smootherstep bevel,
 * convex center magnification, rim-weighted RGB dispersion, tint blending, dual-pole Fresnel
 * caustics (upper-left key rim + lower-right inset internal reflection), and sub-LSB dithering
 * so wide gradients never band.
 */
private const val LIQUID_GLASS_AGSL = """
uniform shader content;
uniform float2 resolution;
uniform float cornerRadius;
uniform float refraction;
uniform float dispersion;
uniform float lensBoost;
uniform float rimStrength;
uniform float4 tintColor;
uniform float darkMode;

float sdRoundedBox(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + float2(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, float2(0.0, 0.0))) - r;
}

float2 sdfNormal(float2 p, float2 b, float r) {
    float dx = sdRoundedBox(p + float2(1.0, 0.0), b, r) - sdRoundedBox(p - float2(1.0, 0.0), b, r);
    float dy = sdRoundedBox(p + float2(0.0, 1.0), b, r) - sdRoundedBox(p - float2(0.0, 1.0), b, r);
    float2 g = float2(dx, dy);
    return g / max(length(g), 0.0001);
}

// C2-continuous ease: zero slope and curvature at both ends, so the bevel has no visible seam.
float smoother(float t) {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

float hash(float2 p) {
    return fract(sin(dot(p, float2(12.9898, 78.233))) * 43758.5453);
}

half4 main(float2 fragCoord) {
    float2 halfSize = resolution * 0.5;
    float minHalf = min(halfSize.x, halfSize.y);
    float r = clamp(cornerRadius, 0.0, minHalf);
    float2 p = fragCoord - halfSize;

    float d = sdRoundedBox(p, halfSize, r);
    float edgeDist = max(-d, 0.0);
    float minDim = min(resolution.x, resolution.y);
    float bevel = clamp(minDim * 0.30, 6.0, 28.0);
    float2 n = sdfNormal(p, halfSize, r);

    // Dome profile: flat plateau, smooth shoulder, steepest bend right at the rim.
    float t = clamp(1.0 - edgeDist / bevel, 0.0, 1.0);
    float s = smoother(t);
    float bend = s * (0.4 + 0.6 * t);

    float refractPx = refraction * clamp(minDim * 0.22, 4.0, 22.0) * bend;
    float2 rimOffset = -n * refractPx;
    float2 centerOffset = -p * (lensBoost * (1.0 - 0.5 * bend));
    float2 baseCoord = fragCoord + rimOffset + centerOffset;

    // Dispersion lives in the shoulder and fades out over the last 2px so the hairline stays neutral.
    float dispWeight = bend * smoothstep(0.0, 2.0, edgeDist);
    float dispPx = dispersion * clamp(minDim * 0.05, 0.6, 4.0) * dispWeight * (0.4 + 0.6 * refraction);
    float2 minBound = float2(0.5, 0.5);
    float2 maxBound = max(resolution - float2(0.5, 0.5), minBound);
    float4 sR = float4(content.eval(clamp(baseCoord + n * dispPx, minBound, maxBound)));
    float4 sG = float4(content.eval(clamp(baseCoord, minBound, maxBound)));
    float4 sB = float4(content.eval(clamp(baseCoord - n * dispPx, minBound, maxBound)));
    float3 refracted = float3(sR.r, sG.g, sB.b);

    // Frost: denser on the plateau, clearer through the bending rim.
    float localTintAlpha = clamp(tintColor.a * (1.0 - 0.22 * bend), 0.0, 0.92);
    float3 color = mix(refracted, tintColor.rgb, localTintAlpha);

    // Dual-pole Fresnel: key light upper-left, secondary internal reflection lower-right.
    float2 keyDir = float2(-0.6, -0.8);
    float key = clamp(dot(n, keyDir), 0.0, 1.0);
    float back = clamp(-dot(n, keyDir), 0.0, 1.0);
    float keyLobe = key * key * (3.0 - 2.0 * key);
    float backLobe = back * back * back;
    float hairline = 1.0 - smoothstep(0.0, 2.4, edgeDist);
    float t2 = t * t;
    float grazing = t2 * t2 * t;
    float insetBand = (edgeDist - bevel * 0.32) / max(bevel * 0.16, 0.5);
    float internalBand = exp(-insetBand * insetBand);

    float spec = rimStrength * mix(1.0, 0.7, darkMode);
    float keyRim = ((0.16 + 0.84 * keyLobe) * hairline + 0.24 * keyLobe * grazing) * spec;
    float backRim = (0.36 * backLobe * hairline + 0.12 * backLobe * internalBand) * spec;
    float3 causticTint = mix(float3(1.0, 1.0, 1.0), clamp(refracted * 1.3 + 0.2, 0.0, 1.0), 0.4);

    float vNorm = clamp(fragCoord.y / max(resolution.y, 1.0), 0.0, 1.0);
    float up = 1.0 - vNorm;
    float topGloss = up * up * up * 0.07 * spec;
    float innerDepth = vNorm * vNorm * vNorm * (1.0 - hairline) * 0.05 * mix(1.0, 0.4, darkMode);

    color = color * (1.0 - innerDepth) + float3(1.0, 1.0, 1.0) * (keyRim * 0.7 + topGloss) + causticTint * backRim;
    color += (hash(fragCoord) - 0.5) / 255.0;
    return half4(clamp(color, 0.0, 1.0), 1.0);
}
"""

@RequiresApi(33)
private fun createAgslGlassEffect(
    shader: RuntimeShader,
    width: Float,
    height: Float,
    cornerRadiusPx: Float,
    blurRadiusPx: Float,
    refraction: Float,
    dispersion: Float,
    lensBoost: Float,
    rimStrength: Float,
    tintColor: Color,
    tintAlpha: Float,
    dark: Boolean,
): RenderEffect? {
    if (width <= 2f || height <= 2f) return null
    val maxCorner = min(width, height) * 0.5f
    shader.setFloatUniform("resolution", width, height)
    shader.setFloatUniform("cornerRadius", cornerRadiusPx.coerceIn(0f, maxCorner))
    shader.setFloatUniform("refraction", refraction.coerceIn(0f, 1.5f))
    shader.setFloatUniform("dispersion", dispersion.coerceIn(0f, 1.5f))
    shader.setFloatUniform("lensBoost", lensBoost.coerceIn(0f, 0.25f))
    shader.setFloatUniform("rimStrength", rimStrength.coerceIn(0f, 1.5f))
    shader.setFloatUniform(
        "tintColor",
        tintColor.red,
        tintColor.green,
        tintColor.blue,
        tintAlpha.coerceIn(0f, 0.94f),
    )
    shader.setFloatUniform("darkMode", if (dark) 1f else 0f)

    val refractEffect = AndroidRenderEffect.createRuntimeShaderEffect(shader, "content")
    val chained = if (blurRadiusPx >= 0.5f) {
        val blurEffect = AndroidRenderEffect.createBlurEffect(blurRadiusPx, blurRadiusPx, Shader.TileMode.CLAMP)
        AndroidRenderEffect.createChainEffect(refractEffect, blurEffect)
    } else {
        refractEffect
    }
    return chained.asComposeRenderEffect()
}

@RequiresApi(31)
private fun createBlurGlassEffect(blurRadiusPx: Float): RenderEffect? {
    if (blurRadiusPx < 0.5f) return null
    return AndroidRenderEffect.createBlurEffect(blurRadiusPx, blurRadiusPx, Shader.TileMode.CLAMP)
        .asComposeRenderEffect()
}

private fun resolveCornerRadiusPx(
    shape: Shape,
    width: Float,
    height: Float,
    layoutDirection: LayoutDirection,
    density: Density,
): Float {
    if (width <= 2f || height <= 2f) return 0f
    return when (val outline = shape.createOutline(Size(width, height), layoutDirection, density)) {
        is Outline.Rounded -> outline.roundRect.topLeftCornerRadius.x.coerceIn(0f, min(width, height) * 0.5f)
        is Outline.Rectangle -> 0f
        is Outline.Generic -> min(width, height) * 0.5f
    }
}

/**
 * Draws the frosted glass tint, subtle inner vertical gloss, and directional Fresnel specular
 * rim highlight for API 28-32 or when no live [BackdropState] is available.
 */
internal fun DrawScope.drawGlassOverlay(
    shape: Shape,
    tintColor: Color,
    tintAlpha: Float,
    rimStrength: Float,
    dark: Boolean,
    drawBaseFill: Boolean,
    borderColor: Color?,
    borderScale: Float,
) {
    if (size.width <= 2f || size.height <= 2f) return
    val outline = shape.createOutline(size, layoutDirection, this)
    val rim = rimStrength.coerceIn(0f, 1.5f)

    if (drawBaseFill) {
        val topAlpha = (tintAlpha + if (dark) 0.06f else 0.08f).coerceIn(0f, 0.96f)
        val bottomAlpha = tintAlpha.coerceIn(0f, 0.94f)
        val topTint = if (dark) Color.White.copy(alpha = 0.08f) else Color.White.copy(alpha = 0.22f)
        drawOutline(
            outline = outline,
            brush = Brush.verticalGradient(
                colors = listOf(
                    tintColor.copy(alpha = topAlpha),
                    tintColor.copy(alpha = bottomAlpha),
                ),
            ),
        )
        drawOutline(
            outline = outline,
            brush = Brush.verticalGradient(
                colors = listOf(topTint, Color.Transparent),
                startY = 0f,
                endY = size.height * 0.58f,
            ),
        )
    }

    // Subtle outer hairline for light-on-light contrast or caller-specified border tint
    val definitionColor = borderColor ?: if (dark) {
        Color.White.copy(alpha = 0.08f * rim)
    } else {
        Color.Black.copy(alpha = 0.09f * (0.4f + 0.6f * rim))
    }
    val baseStrokePx = (1.dp.toPx() * borderScale.coerceIn(0.5f, 2f)).coerceAtLeast(0.75f)
    if (definitionColor.alpha > 0.005f) {
        drawOutline(outline = outline, color = definitionColor, style = Stroke(width = baseStrokePx))
    }

    // Dual-pole Fresnel rim: bright upper-left key light easing through a quiet waist to a softer
    // lower-right pole. Dense eased stops keep the falloff smooth instead of banded.
    if (rim > 0.02f) {
        val tlAlpha = ((if (dark) 0.44f else 0.86f) * rim).coerceIn(0f, 0.95f)
        val midAlpha = ((if (dark) 0.05f else 0.12f) * rim).coerceIn(0f, 0.5f)
        val brAlpha = ((if (dark) 0.22f else 0.44f) * rim).coerceIn(0f, 0.7f)
        val strokePx = (1.15.dp.toPx() * borderScale.coerceIn(0.6f, 1.8f)).coerceAtLeast(1f)
        drawOutline(
            outline = outline,
            brush = Brush.linearGradient(
                colorStops = arrayOf(
                    0.0f to Color.White.copy(alpha = tlAlpha),
                    0.16f to Color.White.copy(alpha = tlAlpha * 0.62f),
                    0.34f to Color.White.copy(alpha = midAlpha * 1.6f),
                    0.52f to Color.White.copy(alpha = midAlpha),
                    0.74f to Color.White.copy(alpha = midAlpha * 0.7f),
                    0.9f to Color.White.copy(alpha = brAlpha * 0.6f),
                    1.0f to Color.White.copy(alpha = brAlpha),
                ),
                start = Offset.Zero,
                end = Offset(size.width, size.height),
            ),
            style = Stroke(width = strokePx),
        )
        // Secondary internal reflection: a faint inset caustic on the lower-right, only where the
        // Canvas path owns the whole look (AGSL draws its own inset band).
        if (drawBaseFill) drawInsetCaustic(shape, rim, dark, strokePx)
    }
}

private fun DrawScope.drawInsetCaustic(shape: Shape, rim: Float, dark: Boolean, strokePx: Float) {
    val inset = 2.2.dp.toPx() + strokePx
    val inner = Size(size.width - inset * 2f, size.height - inset * 2f)
    if (inner.width <= 2f || inner.height <= 2f) return
    val alpha = ((if (dark) 0.10f else 0.20f) * rim).coerceIn(0f, 0.3f)
    val outline = shape.createOutline(inner, layoutDirection, this)
    translate(left = inset, top = inset) {
        drawOutline(
            outline = outline,
            brush = Brush.linearGradient(
                colorStops = arrayOf(
                    0.0f to Color.Transparent,
                    0.62f to Color.Transparent,
                    0.86f to Color.White.copy(alpha = alpha * 0.55f),
                    1.0f to Color.White.copy(alpha = alpha),
                ),
                start = Offset.Zero,
                end = Offset(inner.width, inner.height),
            ),
            style = Stroke(width = (strokePx * 0.8f).coerceAtLeast(0.75f)),
        )
    }
}

/**
 * Reusable Liquid Glass container that samples [LocalBackdrop] when available:
 * - API 33+: chained blur + AGSL optical lens refraction (`sdRoundedBox`, dome rim bend,
 *   center magnification, RGB chromatic dispersion, dual-pole Fresnel caustics, and tint blending).
 * - API 31-32: native `RenderEffect.createBlurEffect` frosted backdrop + Canvas Fresnel rim.
 * - API 28-30 or when no live backdrop is active: translucent frosted glass with vertical sheen
 *   and directional specular rim highlight for guaranteed legibility.
 */
@Composable
fun GlassLensBackdrop(
    shape: Shape,
    tintColor: Color,
    tintAlpha: Float,
    params: LiquidGlassParams,
    modifier: Modifier = Modifier,
    lensBoost: Float = 0.05f,
    refractionScale: Float = 1f,
    blurScale: Float = 1f,
    rimScale: Float = 1f,
    borderColor: Color? = null,
    contentAlignment: Alignment = Alignment.TopStart,
    contentPadding: PaddingValues = PaddingValues(0.dp),
    dark: Boolean = MaterialTheme.colorScheme.surface.luminance() < 0.5f,
    backdrop: BackdropState? = LocalBackdrop.current,
    rootPositionOverride: (() -> Offset)? = null,
    content: @Composable BoxScope.() -> Unit,
) {
    val density = LocalDensity.current
    val layoutDirection = LocalLayoutDirection.current
    val borderScale = LocalDesign.current.config.borderScale

    var myRootPos by remember { mutableStateOf(Offset.Zero) }
    var boxSize by remember { mutableStateOf(IntSize.Zero) }

    val hasValidSize = boxSize.width > 2 && boxSize.height > 2
    val useLiveBackdrop = backdrop != null && backdrop.ready && hasValidSize && Build.VERSION.SDK_INT >= 31
    val blurRadiusPx = (params.blur * blurScale * 18f * density.density * 0.5f).coerceIn(0f, 28f)
    val effectiveRim = (params.rim * rimScale).coerceIn(0f, 1.4f)

    val agslShader = if (Build.VERSION.SDK_INT >= 33) {
        remember { RuntimeShader(LIQUID_GLASS_AGSL) }
    } else {
        null
    }

    val renderEffect: RenderEffect? = remember(
        useLiveBackdrop,
        boxSize,
        shape,
        layoutDirection,
        density,
        blurRadiusPx,
        params,
        refractionScale,
        lensBoost,
        effectiveRim,
        tintColor,
        tintAlpha,
        dark,
    ) {
        if (!useLiveBackdrop) {
            null
        } else {
            val w = boxSize.width.toFloat()
            val h = boxSize.height.toFloat()
            val cornerPx = resolveCornerRadiusPx(shape, w, h, layoutDirection, density)
            if (Build.VERSION.SDK_INT >= 33 && agslShader != null) {
                createAgslGlassEffect(
                    shader = agslShader,
                    width = w,
                    height = h,
                    cornerRadiusPx = cornerPx,
                    blurRadiusPx = blurRadiusPx,
                    refraction = params.refraction * refractionScale,
                    dispersion = params.dispersion * refractionScale,
                    lensBoost = lensBoost,
                    rimStrength = effectiveRim,
                    tintColor = tintColor,
                    tintAlpha = tintAlpha,
                    dark = dark,
                )
            } else if (Build.VERSION.SDK_INT >= 31) {
                createBlurGlassEffect(blurRadiusPx)
            } else {
                null
            }
        }
    }

    Box(
        modifier = modifier
            .clip(shape)
            .onGloballyPositioned { coords ->
                val nextPos = coords.positionInRoot()
                if (nextPos != myRootPos) myRootPos = nextPos
                if (coords.size != boxSize) boxSize = coords.size
            },
        contentAlignment = contentAlignment,
        propagateMinConstraints = true,
    ) {
        if (useLiveBackdrop) {
            val activeBackdrop = checkNotNull(backdrop)
            Box(
                Modifier
                    .matchParentSize()
                    .graphicsLayer {
                        clip = true
                        this.shape = shape
                        this.renderEffect = renderEffect
                    }
                    .drawBehind {
                        if (activeBackdrop.frame >= 0L) {
                            val pos = rootPositionOverride?.invoke() ?: myRootPos
                            val dx = -(pos.x - activeBackdrop.rootPosition.x)
                            val dy = -(pos.y - activeBackdrop.rootPosition.y)
                            translate(left = dx, top = dy) {
                                drawLayer(activeBackdrop.layer)
                            }
                        }
                    },
            )
            // On API 33+, AGSL already draws tint + Fresnel rim; add a subtle definition hairline.
            // On API 31-32, draw tint gradient + full Canvas Fresnel specular rim over the blurred backdrop.
            val isAgslActive = Build.VERSION.SDK_INT >= 33 && renderEffect != null
            Box(
                Modifier
                    .matchParentSize()
                    .drawBehind {
                        drawGlassOverlay(
                            shape = shape,
                            tintColor = tintColor,
                            tintAlpha = tintAlpha,
                            rimStrength = if (isAgslActive) effectiveRim * 0.32f else effectiveRim,
                            dark = dark,
                            drawBaseFill = !isAgslActive,
                            borderColor = borderColor,
                            borderScale = borderScale,
                        )
                    },
            )
        } else {
            // Fallback frosted glass (API 28-30 or controls inside panels where LocalBackdrop is null)
            val fallbackAlpha = (tintAlpha + if (dark) 0.44f else 0.50f).coerceIn(0.52f, 0.92f)
            Box(
                Modifier
                    .matchParentSize()
                    .drawBehind {
                        drawGlassOverlay(
                            shape = shape,
                            tintColor = tintColor,
                            tintAlpha = fallbackAlpha,
                            rimStrength = effectiveRim,
                            dark = dark,
                            drawBaseFill = true,
                            borderColor = borderColor,
                            borderScale = borderScale,
                        )
                    },
            )
        }

        Box(
            Modifier.padding(contentPadding),
            contentAlignment = contentAlignment,
            content = content,
        )
    }
}
