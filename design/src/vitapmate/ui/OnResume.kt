package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.data.Foreground

@Composable
fun <T> rememberOnResume(initial: T, check: () -> T): State<T> = produceState(initial, Foreground.resumes) {
    value = try {
        withContext(Dispatchers.IO) { check() }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        value
    } catch (_: LinkageError) {
        value
    }
}
