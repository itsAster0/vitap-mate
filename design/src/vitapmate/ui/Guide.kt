package vitapmate.ui

import androidx.compose.runtime.*
import androidx.compose.ui.graphics.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.GuideError
import vitapmate.data.AppCore
import vitapmate.data.Problem
import vitapmate.data.ProblemKind
import vitapmate.data.attempt
import vitapmate.data.orNull
import vitapmate.observability.flow

class LoadedGuide<T>(val value: T?, val problem: Problem?, val loading: Boolean, val retry: () -> Unit)

/**
 * A guide Rust keeps ([cached]) and checks with the server ([fetch]): the kept copy at once, then
 * the server's if it changed. A problem shows only when there is nothing to show. Flow `guide.open`.
 */
@Composable
fun <T> rememberGuide(key: Any, cached: (Core) -> T?, fetch: suspend (Core, String) -> T): LoadedGuide<T> {
    var value by remember(key) { mutableStateOf<T?>(null) }
    var problem by remember(key) { mutableStateOf<Problem?>(null) }
    var loading by remember(key) { mutableStateOf(true) }
    var round by remember(key) { mutableIntStateOf(0) }
    LaunchedEffect(key, round) {
        loading = true
        problem = null
        try {
            flow("guide.open") { f ->
                val core = orNull { AppCore.await() }
                if (core == null) {
                    problem = Problem(ProblemKind.OFFLINE, "Couldn't load page", "Check your internet connection and try again.", f, retryable = true, userInitiated = true, scope = null)
                    return@flow
                }
                orNull { withContext(Dispatchers.IO) { cached(core) } }?.let { value = it }
                attempt { withContext(Dispatchers.IO) { fetch(core, f) } }
                    .onSuccess { value = it }
                    .onFailure { e ->
                        if (value != null) return@onFailure
                        problem = if (e is GuideError.NeedsUpdate) Problem(ProblemKind.UNEXPECTED, "Update the app", "This page needs a newer version of the app.", f, retryable = false, userInitiated = true, scope = null)
                        else Problem(ProblemKind.OFFLINE, "Couldn't load page", "Check your internet connection and try again.", f, retryable = true, userInitiated = true, scope = null)
                    }
            }
        } finally {
            loading = false
        }
    }
    return LoadedGuide(value, problem, loading) { round++ }
}

@Composable
fun rememberGuideImage(path: String): ImageBitmap? {
    var image by remember(path) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(path) {
        val core = orNull { AppCore.await() } ?: return@LaunchedEffect
        image = orNull { withContext(Dispatchers.IO) { core.cachedGuideImage(path)?.let { decodeImageFile(it) } } }
        flow("guide.image") { f ->
            orNull { withContext(Dispatchers.IO) { decodeImageFile(core.fetchGuideImage(f, path)) } }?.let { image = it }
        }
    }
    return image
}
