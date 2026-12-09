package vitapmate.features.login

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.vector.ImageVector
import vitapmate.ui.Tone

@Composable
internal fun Callout(icon: ImageVector, tone: Tone, text: String, extra: @Composable () -> Unit = {}) =
    vitapmate.ui.Callout(icon, tone, text, extra = extra)
