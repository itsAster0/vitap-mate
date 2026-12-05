package vitapmate.ui

import androidx.compose.animation.core.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp

private class FlashLatch(var last: Any?) {
    var active = false
}

@Composable
fun Modifier.flashOnChange(key: Any?, shape: Shape, color: Color = MaterialTheme.colorScheme.primary): Modifier {
    val latch = remember { FlashLatch(key) }
    if (key != latch.last) latch.active = true
    if (!latch.active) return this
    val glow = remember { Animatable(0f) }
    LaunchedEffect(key) {
        if (key == latch.last) return@LaunchedEffect
        latch.last = key
        glow.animateTo(1f, tween(Motion.MEDIUM))
        glow.animateTo(0f, tween(Motion.LINGER, easing = EaseOut))
    }
    return drawWithContent {
        drawContent()
        if (glow.value > 0f) drawOutline(shape.createOutline(size, layoutDirection, this), color.copy(alpha = glow.value), style = Stroke(2.dp.toPx()))
    }
}
