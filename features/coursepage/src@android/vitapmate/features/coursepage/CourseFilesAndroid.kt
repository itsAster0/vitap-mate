package vitapmate.features.coursepage

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.webkit.MimeTypeMap
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import java.io.File
import vitapmate.core.Doc
import vitapmate.core.FileLink
import vitapmate.data.Docs
import vitapmate.observability.Log

@Composable
internal actual fun rememberCourseFilePlatform(): CourseFilePlatform {
    val context = LocalContext.current
    return remember(context) { AndroidCourseFilePlatform(context) }
}

private class AndroidCourseFilePlatform(private val context: Context) : CourseFilePlatform {
    override suspend fun download(
        id: String,
        source: String,
        flow: String,
        reuse: Boolean,
        link: suspend () -> FileLink,
    ): Pair<Doc, Boolean> = Docs.download(context, id, source, flow, reuse, link)

    override fun openExternal(doc: Doc, flow: String): Boolean {
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(doc.file.substringAfterLast('.', "").lowercase()) ?: "*/*"
        val saved = Docs.uriOf(doc) ?: error("not saved")
        val uri = saved.let { u ->
            u.path?.takeIf { u.scheme == "file" }?.let { FileProvider.getUriForFile(context, "${context.packageName}.logs", File(it)) } ?: u
        }
        return try {
            context.startActivity(
                Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, mime)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
            )
            true
        } catch (_: ActivityNotFoundException) {
            Log.info("ui.coursepage", "no viewer", flow, mapOf("mime" to mime))
            false
        }
    }
}
