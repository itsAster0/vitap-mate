package vitapmate.ui

import androidx.compose.animation.core.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp

@Composable
fun Modifier.flashOnChange(key: Any?, shape: Shape, color: Color = MaterialTheme.colorScheme.primary): Modifier {
    val last = remember { arrayOf(key) }
    var active by remember { mutableStateOf(false) }
    if (key != last[0]) active = true
    if (!active) return this
    val glow = remember { Animatable(0f) }
    LaunchedEffect(key) {
        if (key == last[0]) return@LaunchedEffect
        last[0] = key
        glow.animateTo(1f, tween(Motion.MEDIUM))
        glow.animateTo(0f, tween(Motion.LINGER, easing = EaseOut))
    }
    return drawWithContent {
        drawContent()
        if (glow.value > 0f) drawOutline(shape.createOutline(size, layoutDirection, this), color.copy(alpha = glow.value), style = Stroke(2.dp.toPx()))
    }
}
