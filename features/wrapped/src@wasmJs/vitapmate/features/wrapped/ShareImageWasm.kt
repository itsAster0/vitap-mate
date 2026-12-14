@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.wrapped

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asSkiaBitmap
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image

internal actual fun encodeImagePng(image: ImageBitmap): ByteArray {
    val data = Image.makeFromBitmap(image.asSkiaBitmap()).encodeToData(EncodedImageFormat.PNG)
        ?: error("couldn't encode PNG")
    return data.bytes
}

/** The browser's share sheet where it takes pictures (most phones), else a PNG in its downloads. */
@Composable
internal actual fun rememberShareWrappedCardPlatform(): suspend (ImageBitmap, String, String) -> Unit = remember {
    { image, semester, slide ->
        val safe = semester.replace(Regex("[^A-Za-z0-9_-]"), "_")
        val png = encodeImagePng(image)
        val data = buildString(png.size) { for (byte in png) append((byte.toInt() and 0xFF).toChar()) }
        sharePng(data, "wrapped-$safe-$slide.png", "VIT-AP Wrapped")
    }
}

/** [data] is the PNG's bytes, one char per byte. */
@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun sharePng(data: String, name: String, title: String): Unit = js(
    """{
    var bytes = new Uint8Array(data.length);
    for (var i = 0; i < data.length; i++) bytes[i] = data.charCodeAt(i);
    var file = new File([bytes], name, { type: 'image/png' });
    var download = function () {
      var url = URL.createObjectURL(file);
      var link = document.createElement('a');
      link.href = url;
      link.download = name;
      document.body.appendChild(link);
      link.click();
      link.remove();
      setTimeout(function () { URL.revokeObjectURL(url); }, 60000);
    };
    var shared = { files: [file], title: title };
    if (!navigator.canShare || !navigator.canShare(shared)) { download(); return; }
    navigator.share(shared).catch(function (e) { if (!e || e.name !== 'AbortError') download(); });
  }""",
)
