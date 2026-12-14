@file:OptIn(ExperimentalWasmJsInterop::class, ExperimentalEncodingApi::class)

package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.io.encoding.Base64
import kotlin.io.encoding.ExperimentalEncodingApi
import kotlin.js.ExperimentalWasmJsInterop
import kotlin.js.JsAny
import kotlin.js.toJsString
import kotlinx.coroutines.suspendCancellableCoroutine
import vitapmate.platform.nowMs
import vitapmate.platform.readFileBytes
import vitapmate.platform.writeFileBytes

internal actual fun decodeImageFile(path: String, longestSide: Int?): ImageBitmap? =
    readFileBytes(path)?.let { bytes ->
        runCatching {
            val image = org.jetbrains.skia.Image.makeFromEncoded(bytes)
            val limit = longestSide?.takeIf { it > 0 }
            val side = maxOf(image.width, image.height)
            if (limit == null || side <= limit) {
                image.toComposeImageBitmap()
            } else {
                val scale = limit.toFloat() / side.toFloat()
                val w = (image.width * scale).toInt().coerceAtLeast(1)
                val h = (image.height * scale).toInt().coerceAtLeast(1)
                val dst = org.jetbrains.skia.Bitmap().apply { allocN32Pixels(w, h) }
                val pixels = dst.peekPixels() ?: return@runCatching image.toComposeImageBitmap()
                image.scalePixels(pixels, org.jetbrains.skia.SamplingMode.LINEAR, true)
                org.jetbrains.skia.Image.makeFromBitmap(dst).toComposeImageBitmap()
            }
        }.getOrNull()
    }

/** The browser's own file chooser, limited to images: the page sees only the one file picked. */
@Composable
internal actual fun rememberAvatarPicker(onPick: (saveAvatar: (suspend () -> Unit)?) -> Unit): () -> Unit {
    val latest = rememberUpdatedState(onPick)
    return remember {
        { pickImageFile { file -> latest.value(file?.let { { saveAvatar(it) } }) } }
    }
}

@Composable
internal actual fun rememberSaveVtopAvatar(): suspend (String) -> Unit = { base64 ->
    // VTOP's base64 may be wrapped in lines; the browser sniffs the real image type.
    saveAvatar("data:image/jpeg;base64,${base64.filterNot(Char::isWhitespace)}".toJsString())
}

/** Crops the photo to a square PNG and saves its name; [source] is a picked `File` or a data URL. */
private suspend fun saveAvatar(source: JsAny) {
    val name = "avatar-${nowMs()}.png"
    writeFileBytes(name, squarePng(source))
    AvatarPhoto.commitPath(name)
}

/** The browser decodes, not Skia, since it also reads HEIC (Safari) and turns photos the right way up. */
private suspend fun squarePng(source: JsAny): ByteArray = suspendCancellableCoroutine { waiting ->
    drawSquarePng(source, AvatarPhoto.SIZE) { dataUrl ->
        if (dataUrl == null) {
            waiting.resumeWithException(IllegalStateException("not an image"))
        } else {
            waiting.resume(Base64.decode(dataUrl.substringAfter(',')))
        }
    }
}

// The input sits in the page until it settles: some browsers drop a detached one's `change`.
@Suppress("UnusedParameter") // read by the js() body
private fun pickImageFile(onPicked: (JsAny?) -> Unit): Unit = js(
    """{
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/*';
    input.style.display = 'none';
    let done = false;
    const finish = (file) => {
        if (done) return;
        done = true;
        input.remove();
        onPicked(file);
    };
    input.addEventListener('change', () => finish(input.files && input.files.length ? input.files[0] : null));
    input.addEventListener('cancel', () => finish(null));
    document.body.appendChild(input);
    input.click();
}""",
)

@Suppress("UnusedParameter") // read by the js() body
private fun drawSquarePng(source: JsAny, side: Int, onDone: (String?) -> Unit): Unit = js(
    """{
    const owned = typeof source !== 'string';
    const url = owned ? URL.createObjectURL(source) : source;
    const finish = (result) => {
        if (owned) URL.revokeObjectURL(url);
        onDone(result);
    };
    const img = new Image();
    img.onload = () => {
        const iw = img.naturalWidth, ih = img.naturalHeight;
        const canvas = document.createElement('canvas');
        canvas.width = side;
        canvas.height = side;
        const ctx = canvas.getContext('2d');
        if (!iw || !ih || !ctx) return finish(null);
        const fill = side / Math.min(iw, ih);
        const w = iw * fill, h = ih * fill;
        ctx.imageSmoothingQuality = 'high';
        ctx.drawImage(img, (side - w) / 2, (side - h) / 2, w, h);
        finish(canvas.toDataURL('image/png'));
    };
    img.onerror = () => finish(null);
    img.src = url;
}""",
)
