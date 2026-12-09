package vitapmate.features.timetable

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import vitapmate.data.istSecond
import vitapmate.ui.nums
import vitapmate.ui.rememberNow

/**
 * "12:05 until it ends" (or starts, unless [ends]) to today's [targetMinute] (India time), large.
 * Ticks once a second on its own, so only this text recomposes, not the agenda.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Countdown(targetMinute: Int, ends: Boolean, modifier: Modifier = Modifier, onReached: () -> Unit = {}) {
    val latestOnReached by rememberUpdatedState(onReached)
    val seconds = (targetMinute * 60 - istSecond(rememberNow(1_000).value)).coerceAtLeast(0)
    LaunchedEffect(targetMinute, ends, seconds == 0) {
        if (seconds == 0) latestOnReached()
    }
    val h = seconds / 3600
    val m = seconds % 3600 / 60
    val s = seconds % 60
    val mm = m.toString().padStart(2, '0')
    val ss = s.toString().padStart(2, '0')
    val value = if (h > 0) "$h:$mm:$ss" else "$m:$ss"
    val prefix = if (ends) "Ends in" else "Starts in"
    Row(
        modifier.testTag("timetable.countdown").clearAndSetSemantics { contentDescription = "$prefix ${if (h > 0) "$h hours " else ""}$m minutes" },
        verticalAlignment = Alignment.Bottom,
    ) {
        Text(value, Modifier.alignByBaseline(), maxLines = 1, style = MaterialTheme.typography.displayMediumEmphasized.nums())
        Spacer(Modifier.width(8.dp))
        Text(if (ends) "until it ends" else "until it starts", Modifier.alignByBaseline(), maxLines = 1, style = MaterialTheme.typography.titleSmall)
    }
}
