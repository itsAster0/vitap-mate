package vitapmate.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import androidx.graphics.shapes.Morph
import androidx.graphics.shapes.RoundedPolygon
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.EXPRESSIVE_ID

enum class StatusShape { Cookie, Sun, Burst, Circle }

private class BadgeLatch(val polygon: RoundedPolygon, val label: String, val solid: Boolean) {
    var animated = false
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun StatusBadge(shape: StatusShape, label: String, tone: Tone, solid: Boolean, modifier: Modifier = Modifier) {
    val targetFill = if (solid) tone.base else tone.subtle
    val targetInk = if (solid) AppTheme.colors.card else tone.onSubtle
    val design = AppTheme.design
    if (design.surface.id != EXPRESSIVE_ID) {
        val fill by animateColorAsState(targetFill, MaterialTheme.motionScheme.slowEffectsSpec())
        val ink by animateColorAsState(targetInk, MaterialTheme.motionScheme.slowEffectsSpec())
        val variant = when (shape) {
            StatusShape.Cookie -> 0
            StatusShape.Sun -> 1
            StatusShape.Burst -> 2
            StatusShape.Circle -> 3
        }
        ThemeBadge(BadgeRole.Status, fill, modifier.size(62.dp), variant = variant) {
            val style = MaterialTheme.typography.titleLargeEmphasized.nums(
                fontSize = if (label.length > 3) 16.sp else 19.sp,
                fontWeight = FontWeight.W800,
                letterSpacing = (-0.5).sp,
            )
            RollingText(label, style = style, color = ink)
        }
        return
    }
    val polygon = when (shape) {
        StatusShape.Cookie -> MaterialShapes.Cookie9Sided
        StatusShape.Sun -> MaterialShapes.Sunny
        StatusShape.Burst -> MaterialShapes.Burst
        StatusShape.Circle -> MaterialShapes.Circle
    }
    val latch = remember { BadgeLatch(polygon, label, solid) }
    if (polygon != latch.polygon || label != latch.label || solid != latch.solid) latch.animated = true
    val fill: Color
    val ink: Color
    val badgeModifier: Modifier
    if (!latch.animated) {
        fill = targetFill
        ink = targetInk
        badgeModifier = modifier.size(62.dp).drawWithCache {
            val path = polygon.toComposePath().apply {
                transform(Matrix().apply { scale(size.width, size.height) })
                translate(size.center - getBounds().center)
            }
            onDrawBehind { drawPath(path, fill) }
        }
    } else {
        var morph by remember { mutableStateOf(Morph(latch.polygon, latch.polygon)) }
        var shown by remember { mutableStateOf(latch.polygon) }
        val progress = remember { Animatable(1f) }
        val spec = MaterialTheme.motionScheme.slowSpatialSpec<Float>()
        LaunchedEffect(polygon) {
            if (polygon == shown) return@LaunchedEffect
            morph = Morph(shown, polygon)
            shown = polygon
            progress.snapTo(0f)
            progress.animateTo(1f, spec)
        }
        val turn = remember { Animatable(0f) }
        val lastLabel = remember { arrayOf(latch.label) }
        LaunchedEffect(label) {
            if (label == lastLabel[0]) return@LaunchedEffect
            lastLabel[0] = label
            if (polygon != MaterialShapes.Cookie9Sided) return@LaunchedEffect
            turn.snapTo(-COOKIE_LOBE)
            turn.animateTo(0f, spec)
        }
        fill = animateColorAsState(targetFill, MaterialTheme.motionScheme.slowEffectsSpec()).value
        ink = animateColorAsState(targetInk, MaterialTheme.motionScheme.slowEffectsSpec()).value
        badgeModifier = modifier.size(62.dp).drawWithCache {
            val path = Path()
            val scale = Matrix().apply { scale(size.width, size.height) }
            onDrawBehind {
                morph.toComposePath(progress.value.coerceIn(0f, 1f), path)
                path.transform(scale)
                path.translate(size.center - path.getBounds().center)
                rotate(turn.value) { drawPath(path, fill) }
            }
        }
    }
    Box(badgeModifier, Alignment.Center) {
        val style = MaterialTheme.typography.titleLargeEmphasized.nums(fontSize = if (label.length > 3) 16.sp else 19.sp, fontWeight = FontWeight.W800, letterSpacing = (-0.5).sp)
        RollingText(label, style = style, color = ink)
    }
}

/** One lobe of [MaterialShapes.Cookie9Sided]: turning by it lands on the same outline. */
private const val COOKIE_LOBE = 360f / 9

private fun RoundedPolygon.toComposePath(path: Path = Path()): Path {
    path.rewind()
    val cubics = this.cubics
    if (cubics.isNotEmpty()) {
        path.moveTo(cubics[0].anchor0X, cubics[0].anchor0Y)
        for (i in cubics.indices) {
            val c = cubics[i]
            path.cubicTo(c.control0X, c.control0Y, c.control1X, c.control1Y, c.anchor1X, c.anchor1Y)
        }
        path.close()
    }
    return path
}

private fun Morph.toComposePath(progress: Float, path: Path = Path()): Path {
    path.rewind()
    var first = true
    forEachCubic(progress) { cubic ->
        if (first) {
            path.moveTo(cubic.anchor0X, cubic.anchor0Y)
            first = false
        }
        path.cubicTo(
            cubic.control0X,
            cubic.control0Y,
            cubic.control1X,
            cubic.control1Y,
            cubic.anchor1X,
            cubic.anchor1Y,
        )
    }
    if (!first) path.close()
    return path
}
