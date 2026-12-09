package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.data.Foreground
import vitapmate.platform.isMissingPlatformApi

@Composable
fun <T> rememberOnResume(initial: T, check: () -> T): State<T> = produceState(initial, Foreground.resumes) {
    value = try {
        withContext(Dispatchers.IO) { check() }
    } catch (e: CancellationException) {
        throw e
    } catch (e: Throwable) {
        if (e is Exception || e.isMissingPlatformApi()) value else throw e
    }
}
