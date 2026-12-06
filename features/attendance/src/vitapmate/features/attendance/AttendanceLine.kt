package vitapmate.features.attendance

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import vitapmate.core.attendanceThreshold
import vitapmate.ui.AppTheme

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun AttendanceLine(
    percent: Double,
    color: Color,
    modifier: Modifier = Modifier,
    thickness: Dp = 8.dp,
    from: Double? = null,
    track: Color = MaterialTheme.colorScheme.surfaceContainerHighest,
    halo: Color = AppTheme.colors.card,
    showThreshold: Boolean = true,
) {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { shown = true }
    val fill by animateFloatAsState(
        if (shown) (percent / 100).toFloat().coerceIn(0f, 1f) else 0f,
        MaterialTheme.motionScheme.slowSpatialSpec(),
    )
    val threshold = remember { attendanceThreshold() / 100f }
    AppTheme.design.controls.ProgressTrack(
        progress = fill,
        color = color,
        modifier = modifier,
        height = thickness,
        trackColor = track,
        haloColor = halo,
        threshold = if (showThreshold) threshold else null,
        marker = from?.let { (it / 100.0).toFloat() },
    )
}
