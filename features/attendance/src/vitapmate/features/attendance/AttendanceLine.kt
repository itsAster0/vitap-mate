package vitapmate.features.attendance

import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import vitapmate.core.attendanceThreshold
import vitapmate.ui.AppTheme
import vitapmate.ui.ProgressBar

/** A [ProgressBar] in percent on the theme's spring, with VTOP's threshold and where it was ([from]). */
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
    val threshold = remember { attendanceThreshold() / 100f }
    ProgressBar(
        value = (percent / 100).toFloat(),
        color = color,
        modifier = modifier,
        height = thickness,
        threshold = if (showThreshold) threshold else null,
        marker = from?.let { (it / 100).toFloat() },
        track = track,
        halo = halo,
        animationSpec = MaterialTheme.motionScheme.slowSpatialSpec(),
    )
}
