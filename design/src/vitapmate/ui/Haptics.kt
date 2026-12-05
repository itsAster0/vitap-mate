package vitapmate.ui

import android.os.Build
import android.view.HapticFeedbackConstants as H
import android.view.View
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalView
import vitapmate.data.Settings

/**
 * M3 Expressive haptics on the view's [View.performHapticFeedback] (so the system's touch feedback
 * setting applies), each falling back to an older constant; nothing with Settings → Haptics off.
 */
@Stable
class Haptics(private val view: View) {
    fun tick() = play(if (Build.VERSION.SDK_INT >= 34) H.SEGMENT_TICK else H.CLOCK_TICK)

    fun toggle(on: Boolean) = play(if (Build.VERSION.SDK_INT >= 34) (if (on) H.TOGGLE_ON else H.TOGGLE_OFF) else H.CLOCK_TICK)

    fun confirm() = play(if (Build.VERSION.SDK_INT >= 30) H.CONFIRM else H.CONTEXT_CLICK)

    fun reject() = play(if (Build.VERSION.SDK_INT >= 30) H.REJECT else H.LONG_PRESS)

    fun threshold() = play(if (Build.VERSION.SDK_INT >= 34) H.GESTURE_THRESHOLD_ACTIVATE else H.CONTEXT_CLICK)

    fun longPress() = play(H.LONG_PRESS)

    fun open() = play(H.CONTEXT_CLICK)

    private fun play(constant: Int) {
        if (Settings.current.haptics) view.performHapticFeedback(constant)
    }
}

@Composable
fun rememberHaptics(): Haptics {
    val view = LocalView.current
    return remember(view) { Haptics(view) }
}

@Composable
fun OpenHaptic() {
    val haptics = rememberHaptics()
    LaunchedEffect(Unit) { haptics.open() }
}
