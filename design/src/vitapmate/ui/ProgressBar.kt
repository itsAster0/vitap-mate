package vitapmate.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.EaseOutCubic
import androidx.compose.animation.core.tween
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

@Composable
fun ProgressBar(value: Float, color: Color, modifier: Modifier = Modifier, height: Dp = 6.dp) {
    val v = remember { Animatable(0f) }
    LaunchedEffect(value) { v.animateTo(value.coerceIn(0f, 1f), tween(Motion.SLOW * 2, easing = EaseOutCubic)) }
    AppTheme.design.controls.ProgressTrack(
        progress = v.value,
        color = color,
        modifier = modifier,
        height = height,
        trackColor = MaterialTheme.colorScheme.surfaceContainerHighest,
        haloColor = AppTheme.colors.card,
    )
}
