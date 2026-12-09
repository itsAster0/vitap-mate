package vitapmate.ui

import androidx.compose.runtime.*
import vitapmate.platform.HapticKind

/**
 * M3 Expressive haptics, gated by Settings → Haptics. Platform implementations map each
 * [HapticKind] to native touch feedback (on Android, `View.performHapticFeedback` so the system's
 * touch feedback setting also applies).
 */
@Stable
class Haptics internal constructor(private val perform: (HapticKind) -> Unit) {
    fun tick() = perform(HapticKind.TICK)

    fun toggle(on: Boolean) = perform(if (on) HapticKind.TOGGLE_ON else HapticKind.TOGGLE_OFF)

    fun confirm() = perform(HapticKind.CONFIRM)

    fun reject() = perform(HapticKind.REJECT)

    fun threshold() = perform(HapticKind.THRESHOLD)

    fun longPress() = perform(HapticKind.LONG_PRESS)

    fun open() = perform(HapticKind.OPEN)
}

@Composable
fun rememberHaptics(): Haptics = rememberPlatformHaptics()

@Composable
fun OpenHaptic() {
    val haptics = rememberHaptics()
    LaunchedEffect(Unit) { haptics.open() }
}

@Composable
internal expect fun rememberPlatformHaptics(): Haptics
