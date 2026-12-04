package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.data.Foreground
import vitapmate.data.attempt

/**
 * [check] (a system-service call) off the main thread, again on each return to the app, as from a
 * system setting; [initial] until it first answers, the last answer when it fails.
 */
@Composable
fun <T> rememberOnResume(initial: T, check: () -> T): State<T> = produceState(initial, Foreground.resumes) {
    value = attempt { withContext(Dispatchers.IO) { check() } }.getOrDefault(value)
}
