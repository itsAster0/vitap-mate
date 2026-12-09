package vitapmate.features.vtop

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import platform.Foundation.NSData
import platform.Foundation.NSError
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.Foundation.NSURLResponse
import platform.Foundation.NSUUID
import platform.WebKit.WKDownload
import platform.WebKit.WKDownloadDelegateProtocol
import platform.darwin.NSObject
import vitapmate.data.AppScope
import vitapmate.data.Docs
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.platform.deleteFileIfExists
import vitapmate.platform.readFileBytes
import vitapmate.ui.ToastTone
import vitapmate.ui.showToast

// WebKit holds a download's delegate weakly. Main thread only.
private val running = mutableSetOf<VtopDownload>()

/** A file the student downloads in VTOP's pages: to a temporary file, then Docs, even once the screen has closed. */
internal class VtopDownload private constructor(private val source: String, private val flow: String?) : NSObject(), WKDownloadDelegateProtocol {
    private val path = NSTemporaryDirectory() + NSUUID().UUIDString
    private var name = ""
    private var mime: String? = null

    override fun download(download: WKDownload, decideDestinationUsingResponse: NSURLResponse, suggestedFilename: String, completionHandler: (NSURL?) -> Unit) {
        name = suggestedFilename
        mime = decideDestinationUsingResponse.MIMEType
        Log.info(VTOP_LOG_SRC, "download started", flow, mapOf("path" to decideDestinationUsingResponse.URL?.path.orEmpty(), "mime" to mime.orEmpty()))
        showToast("Downloading", "$name is saving to your download folder.")
        completionHandler(NSURL.fileURLWithPath(path))
    }

    override fun downloadDidFinish(download: WKDownload) {
        AppScope.launch {
            attempt {
                val bytes = withContext(Dispatchers.IO) { readFileBytes(path) } ?: error("no file")
                Docs.save(name, mime, bytes, source, "$source:$name", flow)
            }.fold({ showToast("Download finished", "$name is in Docs.", tone = ToastTone.Success) }, { failed(it::class.simpleName.orEmpty()) })
            end()
        }
    }

    override fun download(download: WKDownload, didFailWithError: NSError, resumeData: NSData?) {
        failed("${didFailWithError.domain} ${didFailWithError.code}")
        end()
    }

    private fun failed(why: String) {
        Log.warn(VTOP_LOG_SRC, "download failed: $why", flow)
        showToast("Download failed", "Please try the download again.", tone = ToastTone.Error)
    }

    private fun end() {
        deleteFileIfExists(path)
        running -= this
    }

    companion object {
        fun start(download: WKDownload, source: String, flow: String?) {
            download.delegate = VtopDownload(source, flow).also { running += it }
        }
    }
}
