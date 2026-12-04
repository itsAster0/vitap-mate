package vitapmate.ui

import android.graphics.BitmapFactory
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.GuideError
import vitapmate.data.AppCore
import vitapmate.data.Problem
import vitapmate.data.ProblemKind
import vitapmate.data.attempt
import vitapmate.data.orNull
import vitapmate.observability.flow

/** A guide from the server: its [value] once read (the kept copy first), or why it couldn't be, and [retry]. */
class LoadedGuide<T>(val value: T?, val problem: Problem?, val retry: () -> Unit)

/**
 * A guide Rust keeps ([cached]) and checks with the server ([fetch]): the kept copy at once, then
 * the server's if it changed. A problem shows only when there is nothing to show. Flow `guide.open`.
 */
@Composable
fun <T> rememberGuide(key: Any, cached: (Core) -> T?, fetch: suspend (Core, String) -> T): LoadedGuide<T> {
    var value by remember(key) { mutableStateOf<T?>(null) }
    var problem by remember(key) { mutableStateOf<Problem?>(null) }
    var round by remember(key) { mutableIntStateOf(0) }
    LaunchedEffect(key, round) {
        problem = null
        flow("guide.open") { f ->
            val core = orNull { AppCore.await() }
            if (core == null) {
                problem = Problem(ProblemKind.OFFLINE, "Not loaded", "Couldn't load this page. Check your connection and try again.", f, retryable = true, userInitiated = true)
                return@flow
            }
            orNull { withContext(Dispatchers.IO) { cached(core) } }?.let { value = it }
            attempt { withContext(Dispatchers.IO) { fetch(core, f) } }
                .onSuccess { value = it }
                .onFailure { e ->
                    if (value != null) return@onFailure
                    problem = if (e is GuideError.NeedsUpdate) Problem(ProblemKind.UNEXPECTED, "Update the app", "This page needs a newer version of the app.", f, retryable = false, userInitiated = true)
                    else Problem(ProblemKind.OFFLINE, "Not loaded", "Couldn't load this page. Check your connection and try again.", f, retryable = true, userInitiated = true)
                }
        }
    }
    return LoadedGuide(value, problem) { round++ }
}

/** The image at [path] next to a guide, once it's kept (fetched the first time); null until then or when offline. */
@Composable
fun rememberGuideImage(path: String): ImageBitmap? {
    var image by remember(path) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(path) {
        fun decode(file: String) = BitmapFactory.decodeFile(file)?.asImageBitmap()
        val core = orNull { AppCore.await() } ?: return@LaunchedEffect
        image = orNull { withContext(Dispatchers.IO) { core.cachedGuideImage(path)?.let(::decode) } }
        flow("guide.image") { f ->
            orNull { withContext(Dispatchers.IO) { decode(core.fetchGuideImage(f, path)) } }?.let { image = it }
        }
    }
    return image
}
