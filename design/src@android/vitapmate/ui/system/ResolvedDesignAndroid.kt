package vitapmate.ui.system

import android.content.Context
import android.provider.Settings as AndroidSettings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

@Composable
internal actual fun rememberSystemReducedMotion(): Boolean {
    val context = LocalContext.current
    return remember(context) { animatorScale(context) == 0f }
}

private fun animatorScale(context: Context): Float = runCatching {
    AndroidSettings.Global.getFloat(context.contentResolver, AndroidSettings.Global.ANIMATOR_DURATION_SCALE, 1f)
}.getOrDefault(1f)
