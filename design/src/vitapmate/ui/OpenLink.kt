package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalUriHandler

@Composable
fun rememberOpenLink(): (String) -> Unit {
    val uri = LocalUriHandler.current
    return remember(uri) {
        { url ->
            runCatching { uri.openUri(url) }
                .onFailure { showToast("Couldn't open the link", "No app on this phone can open it.", tone = ToastTone.Error) }
        }
    }
}
