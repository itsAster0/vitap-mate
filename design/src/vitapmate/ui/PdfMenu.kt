package vitapmate.ui

import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.FileText
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Printer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.platform.Platform

@Composable
fun PdfMenu(feature: String, open: Boolean, onDismiss: () -> Unit, build: suspend (flow: String) -> String?) {
    val scope = rememberCoroutineScope()
    fun export(print: Boolean) {
        onDismiss()
        scope.launch {
            flow("$feature.pdf") { f ->
                val path = attempt {
                    withContext(Dispatchers.IO) { build(f) }
                }.getOrElse { e ->
                    Log.warn("ui.$feature", "pdf failed: ${e::class.simpleName}", f)
                    return@flow showToast("Couldn't make the PDF", "Please try again.")
                }
                if (path == null) return@flow showToast("Nothing to export yet", "Try again once the page has loaded.")
                Log.info("ui.$feature", "pdf", f, mapOf("how" to if (print) "print" else "share", "bytes" to "${Platform.pdf.fileSize(path)}"))
                attempt { if (print) Platform.pdf.print(path) else Platform.pdf.share(path) }.onFailure {
                    Log.warn("ui.$feature", "pdf ${if (print) "print" else "share"} failed: ${it::class.simpleName}", f)
                    showToast("Couldn't open that", "Please try again.")
                }
            }
        }
    }
    DropdownMenu(open, onDismiss, Modifier.testTag("$feature.pdf")) {
        DropdownMenuItem({ Text("Share as PDF") }, { export(false) }, Modifier.testTag("$feature.pdf.share"), leadingIcon = { Icon(Lucide.FileText, null) })
        DropdownMenuItem({ Text("Print") }, { export(true) }, Modifier.testTag("$feature.pdf.print"), leadingIcon = { Icon(Lucide.Printer, null) })
    }
}
