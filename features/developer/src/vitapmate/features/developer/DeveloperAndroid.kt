package vitapmate.features.developer

import android.content.Intent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import vitapmate.observability.StateDump

@Composable
internal fun rememberStateDumpAction(): () -> Unit {
    val context = LocalContext.current
    return remember(context) {
        { context.sendBroadcast(Intent(StateDump.ACTION).setPackage(context.packageName)) }
    }
}
