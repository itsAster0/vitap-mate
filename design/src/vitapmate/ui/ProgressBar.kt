package vitapmate.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationSpec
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

/**
 * [value] of a track, filling from empty when it first shows. [threshold] is a tick to clear, as 75%
 * attendance, and [marker] a dot where the value was before. All three are 0 to 1. [track] is the
 * part not filled and [halo] what the bar sits on, for the ring around its marks.
 */
@Composable
fun ProgressBar(
    value: Float,
    color: Color,
    modifier: Modifier = Modifier,
    height: Dp = 6.dp,
    threshold: Float? = null,
    marker: Float? = null,
    track: Color = MaterialTheme.colorScheme.surfaceContainerHighest,
    halo: Color = AppTheme.colors.card,
    animationSpec: AnimationSpec<Float> = tween(Motion.SLOW * 2, easing = EaseOutCubic),
) {
    val v = remember { Animatable(0f) }
    LaunchedEffect(value) { v.animateTo(value.coerceIn(0f, 1f), animationSpec) }
    AppTheme.design.controls.ProgressTrack(
        progress = v.value,
        color = color,
        modifier = modifier,
        height = height,
        trackColor = track,
        haloColor = halo,
        threshold = threshold,
        marker = marker,
    )
}
