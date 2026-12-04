package vitapmate.features.developer

import vitapmate.ui.startSafely
import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.data.attempt
import vitapmate.observability.Inspector
import vitapmate.observability.Log

/** Shares the log file through the system share sheet (the `.logs` FileProvider in the manifest). */
suspend fun shareLogs(context: Context) {
    val file = attempt { withContext(Dispatchers.IO) { Inspector.exportFile() } }.getOrElse {
        Log.error("ui.inspector", "export failed: $it")
        return
    }
    val uri = attempt { FileProvider.getUriForFile(context, "${context.packageName}.logs", file) }.getOrElse {
        Log.error("ui.inspector", "share failed: $it")
        return
    }
    val send = Intent(Intent.ACTION_SEND)
        .setType("text/plain")
        .putExtra(Intent.EXTRA_STREAM, uri)
        .putExtra(Intent.EXTRA_SUBJECT, "vitapmate logs")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    // The clip carries the read grant to the share sheet too, so it can preview the file.
    send.clipData = ClipData.newRawUri(file.name, uri)
    context.startSafely(Intent.createChooser(send, "Share logs"), "ui.inspector")
}
