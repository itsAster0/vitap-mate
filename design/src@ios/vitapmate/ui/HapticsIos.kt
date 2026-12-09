package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import vitapmate.platform.Platform

@Composable
internal actual fun rememberPlatformHaptics(): Haptics = remember { Haptics { kind -> Platform.actions.haptic(kind) } }
