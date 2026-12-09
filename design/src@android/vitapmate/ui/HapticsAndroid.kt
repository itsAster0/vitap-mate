package vitapmate.ui

import android.os.Build
import android.view.HapticFeedbackConstants as H
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalView
import vitapmate.data.Settings
import vitapmate.platform.HapticKind

@Composable
internal actual fun rememberPlatformHaptics(): Haptics {
    val view = LocalView.current
    return remember(view) {
        Haptics { kind ->
            if (Settings.current.haptics) view.performHapticFeedback(hapticConstant(kind))
        }
    }
}

private fun hapticConstant(kind: HapticKind): Int = when (kind) {
    HapticKind.TICK -> if (Build.VERSION.SDK_INT >= 34) H.SEGMENT_TICK else H.CLOCK_TICK
    HapticKind.TOGGLE_ON -> if (Build.VERSION.SDK_INT >= 34) H.TOGGLE_ON else H.CLOCK_TICK
    HapticKind.TOGGLE_OFF -> if (Build.VERSION.SDK_INT >= 34) H.TOGGLE_OFF else H.CLOCK_TICK
    HapticKind.CONFIRM -> if (Build.VERSION.SDK_INT >= 30) H.CONFIRM else H.CONTEXT_CLICK
    HapticKind.REJECT -> if (Build.VERSION.SDK_INT >= 30) H.REJECT else H.LONG_PRESS
    HapticKind.THRESHOLD -> if (Build.VERSION.SDK_INT >= 34) H.GESTURE_THRESHOLD_ACTIVATE else H.CONTEXT_CLICK
    HapticKind.LONG_PRESS -> H.LONG_PRESS
    HapticKind.OPEN -> H.CONTEXT_CLICK
}
