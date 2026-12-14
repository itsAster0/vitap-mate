@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import kotlin.js.ExperimentalWasmJsInterop
import vitapmate.data.Settings
import vitapmate.platform.HapticKind

/** Short `navigator.vibrate` pulses where the browser has them (Android Chrome); nothing elsewhere (Safari, desktop). */
@Composable
internal actual fun rememberPlatformHaptics(): Haptics = remember {
    Haptics { kind ->
        if (Settings.current.haptics) {
            when (kind) {
                HapticKind.TICK, HapticKind.TOGGLE_OFF -> vibrate(6, 0, 0)
                HapticKind.TOGGLE_ON, HapticKind.OPEN -> vibrate(10, 0, 0)
                HapticKind.THRESHOLD -> vibrate(14, 0, 0)
                HapticKind.LONG_PRESS -> vibrate(24, 0, 0)
                HapticKind.CONFIRM -> vibrate(10, 50, 16)
                HapticKind.REJECT -> vibrate(18, 60, 18)
            }
        }
    }
}

// Waits for the first tap: before it, browsers refuse vibrate and warn in the console.
@Suppress("UnusedParameter") // read by the js() body
private fun vibrate(firstMs: Int, gapMs: Int, secondMs: Int): Unit = js(
    """{
    if (typeof navigator.vibrate !== 'function') return;
    if (navigator.userActivation && !navigator.userActivation.hasBeenActive) return;
    navigator.vibrate(secondMs > 0 ? [firstMs, gapMs, secondMs] : firstMs);
}""",
)
