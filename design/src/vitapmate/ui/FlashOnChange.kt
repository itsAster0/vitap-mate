package vitapmate.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.EaseOut
import androidx.compose.animation.core.tween
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp

/**
 * A ring of [color] around [shape] that lights up and fades when [key] changes while shown: after a
 * refresh, the cards whose values moved say so. Nothing on the first frame or when nothing changed.
 */
@Composable
fun Modifier.flashOnChange(key: Any?, shape: Shape, color: Color = MaterialTheme.colorScheme.primary): Modifier {
    val glow = remember { Animatable(0f) }
    val last = remember { arrayOf(key) }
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
