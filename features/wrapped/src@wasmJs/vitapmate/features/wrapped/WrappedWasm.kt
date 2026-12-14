package vitapmate.features.wrapped

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import vitapmate.ui.LocalNav

@Composable
internal actual fun rememberCloseWrapped(): () -> Unit {
    val nav = LocalNav.current
    return remember(nav) { nav::pop }
}
