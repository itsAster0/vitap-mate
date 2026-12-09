package vitapmate.features.login

import androidx.compose.runtime.Composable
import androidx.compose.ui.window.DialogProperties

/**
 * Picks a JSON file through the platform's document picker and reads its bytes off the main thread.
 * Cancelling does nothing; unreadable files deliver `null` to [onPicked].
 */
@Composable
internal expect fun rememberJsonFilePicker(onPicked: (ByteArray?) -> Unit): () -> Unit

/**
 * Opens a web link in a browser; returns true when opened, or copies the link and returns false
 * when none is available.
 */
@Composable
internal expect fun rememberBrowserOpener(): (String) -> Boolean

internal expect fun fullScreenDialogProperties(): DialogProperties
