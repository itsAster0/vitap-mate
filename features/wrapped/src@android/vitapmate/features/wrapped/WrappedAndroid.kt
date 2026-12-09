package vitapmate.features.wrapped

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

@Composable
internal actual fun rememberCloseWrapped(): () -> Unit {
    val context = LocalContext.current
    return remember(context) {
        {
            context.activity()?.let {
                @Suppress("DEPRECATION")
                it.onBackPressed()
            }
        }
    }
}

private tailrec fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}
