package vitapmate.themes.liquidglass

import android.graphics.RenderEffect as AndroidRenderEffect
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RenderEffect
import androidx.compose.ui.graphics.asComposeRenderEffect
import kotlin.math.min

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

internal actual fun supportsLiveGlassBackdrop(): Boolean = Build.VERSION.SDK_INT >= 31

@Composable
internal actual fun rememberPlatformGlassEffect(
    enabled: Boolean,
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
): PlatformGlassEffect {
    val agslShader = if (Build.VERSION.SDK_INT >= 33) {
        remember { runCatching { RuntimeShader(LIQUID_GLASS_AGSL) }.getOrNull() }
    } else {
        null
    }
    return remember(
        enabled,
        width,
        height,
        cornerRadiusPx,
        blurRadiusPx,
        refraction,
        dispersion,
        lensBoost,
        rimStrength,
        tintColor,
        tintAlpha,
        dark,
    ) {
        if (!enabled) {
            PlatformGlassEffect(renderEffect = null, ownsBaseFillAndRim = false)
        } else if (Build.VERSION.SDK_INT >= 33 && agslShader != null) {
            val effect = createAgslGlassEffect(
                shader = agslShader,
                width = width,
                height = height,
                cornerRadiusPx = cornerRadiusPx,
                blurRadiusPx = blurRadiusPx,
                refraction = refraction,
                dispersion = dispersion,
                lensBoost = lensBoost,
                rimStrength = rimStrength,
                tintColor = tintColor,
                tintAlpha = tintAlpha,
                dark = dark,
            )
            PlatformGlassEffect(renderEffect = effect, ownsBaseFillAndRim = effect != null)
        } else if (Build.VERSION.SDK_INT >= 31) {
            PlatformGlassEffect(
                renderEffect = createBlurGlassEffect(blurRadiusPx),
                ownsBaseFillAndRim = false,
            )
        } else {
            PlatformGlassEffect(renderEffect = null, ownsBaseFillAndRim = false)
        }
    }
}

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
    if (!width.isFinite() || !height.isFinite() || width <= 2f || height <= 2f) return null
    return runCatching {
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
        val chained = if (blurRadiusPx.isFinite() && blurRadiusPx >= 0.5f) {
            val blurEffect = AndroidRenderEffect.createBlurEffect(blurRadiusPx, blurRadiusPx, Shader.TileMode.CLAMP)
            AndroidRenderEffect.createChainEffect(refractEffect, blurEffect)
        } else {
            refractEffect
        }
        chained.asComposeRenderEffect()
    }.getOrNull()
}

@RequiresApi(31)
private fun createBlurGlassEffect(blurRadiusPx: Float): RenderEffect? {
    if (!blurRadiusPx.isFinite() || blurRadiusPx < 0.5f) return null
    return runCatching {
        AndroidRenderEffect.createBlurEffect(blurRadiusPx, blurRadiusPx, Shader.TileMode.CLAMP)
            .asComposeRenderEffect()
    }.getOrNull()
}
