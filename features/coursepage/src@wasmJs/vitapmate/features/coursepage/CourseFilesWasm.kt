@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.coursepage

import androidx.compose.runtime.Composable
import vitapmate.core.Doc
import vitapmate.core.FileLink
import vitapmate.data.Docs
import vitapmate.observability.Log

@Composable
internal actual fun rememberCourseFilePlatform(): CourseFilePlatform = WasmCourseFilePlatform

private object WasmCourseFilePlatform : CourseFilePlatform {
    override suspend fun download(
        id: String,
        source: String,
        flow: String,
        reuse: Boolean,
        link: suspend () -> FileLink,
    ): Pair<Doc, Boolean> = Docs.download(id, source, flow, reuse, link)

    /**
     * A new tab, where the browser shows what it can (PDFs, pictures, text). The download has
     * often outlasted the tap that asked for it, and a browser blocks a tab opened later: the
     * file is then saved to the browser's downloads instead.
     */
    override fun openExternal(doc: Doc, flow: String): Boolean {
        val mime = Docs.mimeOf(doc.file)
        val bytes = Docs.readBytes(doc).toBinaryString()
        if (!openBlobInTab(bytes, mime)) {
            Log.info("ui.coursepage", "tab blocked, downloading", flow, mapOf("mime" to mime))
            downloadBlob(bytes, doc.file, mime)
        }
        return true
    }
}

/** One char per byte: the cheapest way to hand bytes to JavaScript without a library. */
private fun ByteArray.toBinaryString(): String = buildString(size) {
    for (byte in this@toBinaryString) append((byte.toInt() and 0xFF).toChar())
}

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun openBlobInTab(data: String, mime: String): Boolean = js(
    """{
    var bytes = new Uint8Array(data.length);
    for (var i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
    var url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    var tab = window.open(url, '_blank');
    setTimeout(function () { URL.revokeObjectURL(url); }, 300000);
    if (!tab) return false;
    tab.opener = null;
    return true;
  }""",
)

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun downloadBlob(data: String, name: String, mime: String): Unit = js(
    """{
    var bytes = new Uint8Array(data.length);
    for (var i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
    var url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    var link = document.createElement('a');
    link.href = url;
    link.download = name;
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(function () { URL.revokeObjectURL(url); }, 60000);
  }""",
)
