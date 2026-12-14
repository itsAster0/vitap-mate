@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.platform

import kotlin.js.ExperimentalWasmJsInterop
import kotlin.js.JsAny
import vitapmate.data.Downloads
import vitapmate.data.PDF_HEIGHT
import vitapmate.data.PDF_WIDTH
import vitapmate.data.PdfCanvas
import vitapmate.data.PdfTable
import vitapmate.data.Settings
import vitapmate.data.draw
import vitapmate.host.toJsUint8Array

object WebPlatformServices {
    /** Browser password managers offer to save/fill form inputs natively; passwords stay no-op. */
    fun install() = Platform.install(
        actions = WebPlatformActions,
        pdf = WebPlatformPdf,
        biometricFetch = WebBiometricFetch,
    )
}

private object WebPlatformActions : PlatformActions {
    override val capabilities = PlatformCapabilities(
        dynamicWallpaper = false,
        liveUpdates = false,
        classMode = false,
        assistant = false,
        calendarSync = false,
        appIconChange = false,
        downloadFolderPicker = false,
        backgroundSync = false,
        httpEngineToggle = false,
    )

    override fun copyText(label: String, text: String): Boolean =
        runCatching { jsCopyText(text) }.getOrDefault(false)

    override fun openUrl(url: String): Boolean {
        val scheme = url.substringBefore(':', missingDelimiterValue = "").lowercase()
        if (scheme != "http" && scheme != "https" && scheme != "mailto") return false
        return runCatching { jsOpenExternal(url) }.getOrDefault(false)
    }

    override fun openMailApp(): Boolean = false

    override fun canNotify(): Boolean = runCatching { jsCanNotify() }.getOrDefault(false)

    override fun shareText(title: String, text: String): Boolean {
        if (runCatching { jsTryShareText(title, text) }.getOrDefault(false)) return true
        return copyText(title, text)
    }

    override fun shareFile(path: String, mime: String, title: String): Boolean {
        val bytes = readFileBytes(path) ?: return false
        val fileName = path.substringAfterLast('/').ifEmpty { "file" }
        val jsBytes = bytes.toJsUint8Array()
        if (runCatching { jsTryShareFile(title, fileName, mime, jsBytes) }.getOrDefault(false)) {
            return true
        }
        Downloads.triggerDownload(fileName, mime, bytes)
        return true
    }

    override fun shareFiles(paths: List<String>, mime: String, title: String): Boolean {
        var any = false
        for (path in paths) {
            if (shareFile(path, mime, title)) any = true
        }
        return any
    }

    override fun openFile(path: String, mime: String): Boolean {
        val bytes = readFileBytes(path) ?: return false
        val fileName = path.substringAfterLast('/').ifEmpty { "file" }
        val inlinePreview = mime == "application/pdf" ||
            mime.startsWith("image/") ||
            mime == "text/plain"
        if (inlinePreview && runCatching { jsOpenBlobTab(bytes.toJsUint8Array(), mime) }.getOrDefault(false)) {
            return true
        }
        Downloads.triggerDownload(fileName, mime, bytes)
        return true
    }

    override fun haptic(kind: HapticKind) {
        if (!Settings.current.haptics) return
        val durationMs = when (kind) {
            HapticKind.TICK, HapticKind.TOGGLE_ON, HapticKind.TOGGLE_OFF -> 8
            HapticKind.THRESHOLD, HapticKind.OPEN -> 12
            HapticKind.CONFIRM -> 18
            HapticKind.LONG_PRESS -> 24
            HapticKind.REJECT -> 35
        }
        runCatching { jsVibrate(durationMs) }
    }
}

private object WebPlatformPdf : PlatformPdf {
    override fun write(name: String, title: String, lines: List<String>, tables: List<PdfTable>): String {
        val bytes = MinimalPdfWriter().apply { draw(title, lines, tables) }.finish()
        val path = "$cacheDir/share/$name.pdf"
        writeFileBytes(path, bytes)
        return path
    }

    override fun share(path: String) {
        WebPlatformActions.shareFile(path, "application/pdf", path.substringAfterLast('/'))
    }

    override fun print(path: String) {
        val bytes = readFileBytes(path) ?: return
        if (!runCatching { jsPrintPdfBlob(bytes.toJsUint8Array()) }.getOrDefault(false)) {
            Downloads.triggerDownload(path.substringAfterLast('/'), "application/pdf", bytes)
        }
    }

    override fun fileSize(path: String): Long = readFileBytes(path)?.size?.toLong() ?: 0L
}

/**
 * Pure-Kotlin PDF 1.4 writer over [PdfCanvas] using built-in Type1 Helvetica / Helvetica-Bold
 * fonts so PDF exports work offline in any browser with zero dependencies.
 */
private class MinimalPdfWriter : PdfCanvas {
    private val pages = ArrayList<StringBuilder>()

    override fun newPage() {
        pages.add(StringBuilder())
    }

    override fun text(text: String, x: Float, y: Float, width: Float, size: Float, bold: Boolean, argb: Int) {
        val page = pages.lastOrNull() ?: return
        val maxChars = ((width / (size * 0.55f)).toInt()).coerceAtLeast(1)
        val clipped = if (text.length > maxChars && maxChars > 1) {
            text.take(maxChars - 1) + "..."
        } else {
            text.take(maxChars)
        }
        val pdfY = PDF_HEIGHT - y
        val font = if (bold) "/F2" else "/F1"
        val rgb = pdfRgb(argb)
        page.append("BT ")
            .append(rgb).append(" rg ")
            .append(font).append(' ').append(fmt(size)).append(" Tf ")
            .append(fmt(x)).append(' ').append(fmt(pdfY)).append(" Td (")
            .append(escapePdfString(clipped))
            .append(") Tj ET\n")
    }

    override fun rule(fromX: Float, toX: Float, y: Float, argb: Int) {
        val page = pages.lastOrNull() ?: return
        val pdfY = PDF_HEIGHT - y
        page.append(pdfRgb(argb)).append(" RG 0.5 w ")
            .append(fmt(fromX)).append(' ').append(fmt(pdfY)).append(" m ")
            .append(fmt(toX)).append(' ').append(fmt(pdfY)).append(" l S\n")
    }

    fun finish(): ByteArray {
        val pageList = if (pages.isEmpty()) listOf(StringBuilder()) else pages
        // Object layout:
        // 1: Catalog, 2: Pages, 3: Helvetica (/F1), 4: Helvetica-Bold (/F2),
        // then per page i: (5 + 2*i) Page, (6 + 2*i) Content stream.
        val objects = ArrayList<String>(4 + pageList.size * 2)
        val pageIds = (pageList.indices).map { 5 + it * 2 }
        objects.add("<< /Type /Catalog /Pages 2 0 R >>")
        objects.add("<< /Type /Pages /Kids [${pageIds.joinToString(" ") { "$it 0 R" }}] /Count ${pageList.size} >>")
        objects.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
        objects.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>")

        for (i in pageList.indices) {
            val contentId = 6 + i * 2
            val stream = pageList[i].toString()
            objects.add(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 $PDF_WIDTH $PDF_HEIGHT] " +
                    "/Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents $contentId 0 R >>",
            )
            objects.add("<< /Length ${stream.length} >>\nstream\n${stream}endstream")
        }

        val out = StringBuilder("%PDF-1.4\n")
        val offsets = IntArray(objects.size)
        for (i in objects.indices) {
            offsets[i] = out.length
            out.append(i + 1).append(" 0 obj\n").append(objects[i]).append("\nendobj\n")
        }
        val xrefOffset = out.length
        out.append("xref\n0 ").append(objects.size + 1).append("\n")
        out.append("0000000000 65535 f \n")
        for (offset in offsets) {
            out.append(offset.toString().padStart(10, '0')).append(" 00000 n \n")
        }
        out.append("trailer\n<< /Size ").append(objects.size + 1).append(" /Root 1 0 R >>\n")
        out.append("startxref\n").append(xrefOffset).append("\n%%EOF\n")
        return out.toString().encodeToByteArray()
    }

    private fun escapePdfString(value: String): String = buildString(value.length) {
        for (ch in value) {
            when {
                ch == '\\' || ch == '(' || ch == ')' -> append('\\').append(ch)
                ch.code in 32..126 -> append(ch)
                else -> append('?')
            }
        }
    }

    private fun pdfRgb(argb: Int): String {
        val r = ((argb ushr 16) and 0xFF) / 255f
        val g = ((argb ushr 8) and 0xFF) / 255f
        val b = (argb and 0xFF) / 255f
        return "${fmt(r)} ${fmt(g)} ${fmt(b)}"
    }

    private fun fmt(v: Float): String {
        val scaled = (v * 100f).toInt()
        val sign = if (scaled < 0) "-" else ""
        val absScaled = kotlin.math.abs(scaled)
        val whole = absScaled / 100
        val frac = absScaled % 100
        return if (frac == 0) "$sign$whole" else "$sign$whole.${frac.toString().padStart(2, '0')}"
    }
}

@Suppress("UnusedParameter")
private fun jsCopyText(text: String): Boolean = js(
    """
    (() => {
      if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).catch(() => {});
        return true;
      }
      if (typeof document === 'undefined') return false;
      const el = document.createElement('textarea');
      el.value = text;
      el.setAttribute('readonly', '');
      el.style.position = 'fixed';
      el.style.opacity = '0';
      document.body.appendChild(el);
      el.select();
      const ok = document.execCommand('copy');
      document.body.removeChild(el);
      return Boolean(ok);
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsOpenExternal(url: String): Boolean = js(
    """
    (() => {
      if (typeof window === 'undefined') return false;
      window.open(url, '_blank', 'noopener,noreferrer');
      return true;
    })()
    """,
)

private fun jsCanNotify(): Boolean =
    js("(typeof Notification !== 'undefined' && Notification.permission === 'granted')")

@Suppress("UnusedParameter")
private fun jsTryShareText(title: String, text: String): Boolean = js(
    """
    (() => {
      if (typeof navigator === 'undefined' || typeof navigator.share !== 'function') return false;
      navigator.share({ title, text }).catch(() => {});
      return true;
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsTryShareFile(title: String, fileName: String, mime: String, bytes: JsAny): Boolean = js(
    """
    (() => {
      if (typeof navigator === 'undefined' || typeof navigator.share !== 'function' || typeof File === 'undefined') {
        return false;
      }
      const file = new File([bytes], fileName, { type: mime });
      if (typeof navigator.canShare === 'function' && !navigator.canShare({ files: [file] })) {
        return false;
      }
      navigator.share({ title, files: [file] }).catch(() => {});
      return true;
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsOpenBlobTab(bytes: JsAny, mime: String): Boolean = js(
    """
    (() => {
      if (typeof window === 'undefined' || typeof Blob === 'undefined' || typeof URL === 'undefined') {
        return false;
      }
      const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
      const opened = window.open(url, '_blank', 'noopener,noreferrer');
      setTimeout(() => URL.revokeObjectURL(url), 60000);
      return opened !== null;
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsPrintPdfBlob(bytes: JsAny): Boolean = js(
    """
    (() => {
      if (typeof window === 'undefined' || typeof Blob === 'undefined' || typeof URL === 'undefined') {
        return false;
      }
      const url = URL.createObjectURL(new Blob([bytes], { type: 'application/pdf' }));
      const tab = window.open(url, '_blank');
      if (!tab) {
        URL.revokeObjectURL(url);
        return false;
      }
      tab.addEventListener('load', () => { try { tab.print(); } catch (_) {} }, { once: true });
      setTimeout(() => URL.revokeObjectURL(url), 60000);
      return true;
    })()
    """,
)

@Suppress("UnusedParameter")
private fun jsVibrate(durationMs: Int): Unit = js(
    """
    {
      if (typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function') {
        navigator.vibrate(durationMs);
      }
    }
    """,
)
