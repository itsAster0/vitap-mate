package vitapmate.features.coursepage

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.Doc
import vitapmate.core.DocKind
import vitapmate.core.FileLink
import vitapmate.data.AppCore
import vitapmate.data.Docs
import vitapmate.data.askedOtp
import vitapmate.data.attempt
import vitapmate.data.problemOf
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.DetailOpener
import vitapmate.ui.showToast

internal interface CourseFilePlatform {
    suspend fun download(
        id: String,
        source: String,
        flow: String,
        reuse: Boolean,
        link: suspend () -> FileLink,
    ): Pair<Doc, Boolean>

    fun openExternal(doc: Doc, flow: String): Boolean
}

@Composable
internal expect fun rememberCourseFilePlatform(): CourseFilePlatform

@Composable
internal fun rememberCourseFileOpener(
    opener: DetailOpener,
): suspend (id: String, kind: String, keep: Boolean, fetch: suspend (Core, String) -> FileLink) -> Unit {
    val platform = rememberCourseFilePlatform()
    return remember(platform, opener) {
        { id, kind, keep, fetch -> openCourseFile(platform, opener, id, kind, keep, fetch) }
    }
}

internal suspend fun openCourseFile(
    platform: CourseFilePlatform,
    opener: DetailOpener,
    id: String,
    kind: String,
    keep: Boolean,
    fetch: suspend (Core, String) -> FileLink,
) {
    attempt {
        flow("coursepage.file") { f ->
            val (doc, kept) = platform.download("coursepage:$id", "coursepage", f, reuse = keep) {
                withContext(Dispatchers.IO) { fetch(AppCore.await(), f) }
            }
            Log.info("ui.coursepage", "file ready", f, mapOf("kind" to kind, "kept" to "$kept", "bytes" to "${doc.size}"))
            if (doc.kind != DocKind.FILE) {
                opener.open("docs", doc.id, doc.name)
                return@flow
            }
            Docs.opened(doc.id)
            if (!platform.openExternal(doc, f)) {
                showToast("Saved to Docs", "No app on this phone opens this file.")
            }
        }
    }.onFailure { e ->
        if (askedOtp(e)) return
        showToast("Couldn't get the file", problemOf(e, "").message)
    }
}
