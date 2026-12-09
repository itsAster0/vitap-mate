package vitapmate.features.developer

import androidx.compose.runtime.Composable

@Composable
internal expect fun rememberStateDumpAction(): () -> Unit

internal expect fun clearWebViewCookies()
