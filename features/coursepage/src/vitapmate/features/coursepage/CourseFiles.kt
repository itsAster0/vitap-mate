package vitapmate.features.coursepage

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.domain.FileLink
import vitapmate.data.AppCore
import vitapmate.domain.DocKind
import vitapmate.data.Docs
import vitapmate.data.askedOtp
import vitapmate.data.problemOf
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.DetailOpener
import vitapmate.ui.showToast
import vitapmate.data.attempt

/**
 * Flow `coursepage.file`: Android's DownloadManager fetches the VTOP file from the link Rust signs
 * ([Docs.download]), it moves to the download folder (Docs) as document `coursepage:<id>` (source
 * `coursepage`), and opens in Docs' built-in viewer when supported (else the phone's viewer). With
 * [keep], a copy already in Docs opens without fetching (lecture material and syllabi don't
 * change); otherwise the new copy replaces it. Failures are a toast; a re-login's OTP opens its
 * prompt instead.
 */
internal suspend fun openCourseFile(
    context: Context,
    opener: DetailOpener,
    id: String,
    kind: String,
    keep: Boolean,
    fetch: suspend (Core, String) -> FileLink,
) {
    attempt {
        flow("coursepage.file") { f ->
            val (doc, kept) = Docs.download(context, "coursepage:$id", "coursepage", f, reuse = keep) { withContext(Dispatchers.IO) { fetch(AppCore.await(), f) } }
            Log.info("ui.coursepage", "file ready", f, mapOf("kind" to kind, "kept" to "$kept", "bytes" to "${doc.size}"))
            if (doc.kind != DocKind.FILE) {
                opener.open("docs", doc.id, doc.name)
                return@flow
            }
            Docs.opened(doc.id)
            val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(doc.file.substringAfterLast('.', "").lowercase()) ?: "*/*"
            // Just saved, so in the download folder.
            val saved = Docs.uriOf(doc) ?: error("not saved")
            val uri = saved.let { u -> u.path?.takeIf { u.scheme == "file" }?.let { FileProvider.getUriForFile(context, "${context.packageName}.logs", File(it)) } ?: u }
            try {
                context.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
            } catch (_: ActivityNotFoundException) {
                Log.info("ui.coursepage", "no viewer", f, mapOf("mime" to mime))
                showToast("Saved to Docs", "No app on this phone opens this file.")
            }
        }
    }.onFailure { e ->
        if (askedOtp(e)) return
        showToast("Couldn't get the file", problemOf(e, "").message)
    }
}
