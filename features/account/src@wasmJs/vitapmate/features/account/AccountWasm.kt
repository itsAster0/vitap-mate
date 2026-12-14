@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.account

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState

/** The browser's own prompt; a browser without notifications (or one that already said no) reports false. */
@Composable
internal actual fun rememberNotificationPermissionRequester(onResult: (Boolean) -> Unit): () -> Unit {
    val currentOnResult by rememberUpdatedState(onResult)
    return remember { { requestNotificationPermission { granted -> currentOnResult(granted) } } }
}

/** A page can't be drawn over by another app, so there is nothing to guard. */
@Composable
internal actual fun GuardTapjacking() = Unit

@Composable
internal actual fun FeedbackBackHandler(onBack: () -> Unit) = Unit

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun requestNotificationPermission(onResult: (Boolean) -> Unit): Unit = js(
    """{
    if (!('Notification' in window)) { onResult(false); return; }
    Promise.resolve(Notification.requestPermission()).then(
      function (permission) { onResult(permission === 'granted'); },
      function () { onResult(false); }
    );
  }""",
)
