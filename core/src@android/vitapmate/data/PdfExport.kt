package vitapmate.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import android.app.Activity
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.pdf.PdfDocument
import android.os.Bundle
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintManager
import android.text.TextPaint
import android.text.TextUtils
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileOutputStream

object PdfExport {
    private class Canvas(private val doc: PdfDocument) : PdfCanvas {
        private val paint = TextPaint(Paint.ANTI_ALIAS_FLAG)
        private val line = Paint().apply { strokeWidth = 0.5f }
        private var page: PdfDocument.Page? = null
        private var pages = 0

        override fun newPage() {
            finish()
            page = doc.startPage(PdfDocument.PageInfo.Builder(PDF_WIDTH, PDF_HEIGHT, ++pages).create())
        }

        override fun text(text: String, x: Float, y: Float, width: Float, size: Float, bold: Boolean, argb: Int) {
            paint.textSize = size
            paint.typeface = if (bold) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
            paint.color = argb
            page?.canvas?.drawText(TextUtils.ellipsize(text, paint, width, TextUtils.TruncateAt.END).toString(), x, y, paint)
        }

        override fun rule(fromX: Float, toX: Float, y: Float, argb: Int) {
            line.color = argb
            page?.canvas?.drawLine(fromX, y, toX, y, line)
        }

        fun finish() {
            page?.let(doc::finishPage)
            page = null
        }
    }

    fun write(context: Context, name: String, title: String, lines: List<String>, tables: List<PdfTable>): File {
        val doc = PdfDocument()
        Canvas(doc).apply { draw(title, lines, tables) }.finish()
        val file = File(context.cacheDir, "share").apply { mkdirs() }.resolve("$name.pdf")
        FileOutputStream(file).use(doc::writeTo)
        doc.close()
        return file
    }

    fun share(context: Context, file: File) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.logs", file)
        val send = Intent(Intent.ACTION_SEND).setType("application/pdf").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(file.name, uri)
        val chooser = Intent.createChooser(send, file.name)
        if (context !is Activity) chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(chooser)
    }

    fun print(context: Context, file: File) {
        context.getSystemService(PrintManager::class.java)?.print(
            file.nameWithoutExtension,
            object : PrintDocumentAdapter() {
                override fun onLayout(old: PrintAttributes?, new: PrintAttributes, signal: CancellationSignal?, callback: LayoutResultCallback, extras: Bundle?) =
                    callback.onLayoutFinished(PrintDocumentInfo.Builder(file.name).setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT).build(), old != new)

                // Android calls this on the main thread; the copy runs off it, and a failure reports back instead of crashing.
                override fun onWrite(pages: Array<PageRange>, destination: ParcelFileDescriptor, signal: CancellationSignal?, callback: WriteResultCallback) {
                    AppScope.launch {
                        attempt { withContext(Dispatchers.IO) { FileOutputStream(destination.fileDescriptor).use { out -> file.inputStream().use { it.copyTo(out) } } } }
                            .onSuccess { callback.onWriteFinished(arrayOf(PageRange.ALL_PAGES)) }
                            .onFailure { callback.onWriteFailed(it.message) }
                    }
                }
            },
            null,
        )
    }
}
