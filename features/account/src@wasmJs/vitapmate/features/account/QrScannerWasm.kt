@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.account

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.graphics.Color
import kotlin.math.roundToInt

/**
 * A camera QR scanner drawn over the page, using the browser's `BarcodeDetector` (Chrome on Android,
 * ChromeOS and macOS). Browsers without it, without a camera, or with the camera refused report
 * [onUnavailable], so the caller falls back to typing the code. Its colours come from the theme.
 */
@Composable
internal actual fun rememberQrScannerPlatform(
    onResult: (String) -> Unit,
    onUnavailable: (String) -> Unit,
): () -> Unit {
    val currentOnResult by rememberUpdatedState(onResult)
    val currentOnUnavailable by rememberUpdatedState(onUnavailable)
    val scheme = MaterialTheme.colorScheme
    val scrim = scheme.scrim.copy(alpha = 0.85f).css()
    val surface = scheme.surfaceContainerHigh.css()
    val onSurface = scheme.onSurface.css()
    return remember(scrim, surface, onSurface) {
        { scanQrCode(scrim, surface, onSurface, { currentOnResult(it) }, { currentOnUnavailable(it) }) }
    }
}

private fun Color.css(): String =
    "rgba(${(red * 255).roundToInt()},${(green * 255).roundToInt()},${(blue * 255).roundToInt()},$alpha)"

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun scanQrCode(
    scrim: String,
    surface: String,
    onSurface: String,
    onResult: (String) -> Unit,
    onUnavailable: (String) -> Unit,
): Unit = js(
    """{
    if (!('BarcodeDetector' in window) || !navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
      onUnavailable('no_camera');
      return;
    }
    BarcodeDetector.getSupportedFormats().then(function (formats) {
      if (formats.indexOf('qr_code') < 0) { onUnavailable('no_camera'); return; }
      return navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' }, audio: false }).then(function (stream) {
        var detector = new BarcodeDetector({ formats: ['qr_code'] });
        var root = document.createElement('div');
        root.setAttribute('role', 'dialog');
        root.setAttribute('aria-label', 'Scan QR code');
        root.style.cssText = 'position:fixed;inset:0;z-index:2147483647;display:flex;align-items:center;justify-content:center;background:' + scrim;
        var video = document.createElement('video');
        video.muted = true;
        video.playsInline = true;
        video.srcObject = stream;
        video.style.cssText = 'width:min(88vw,480px);aspect-ratio:1;object-fit:cover;border-radius:28px;background:' + surface;
        var cancel = document.createElement('button');
        cancel.type = 'button';
        cancel.textContent = 'Cancel';
        cancel.style.cssText = 'position:absolute;top:max(16px,env(safe-area-inset-top));right:16px;height:40px;padding:0 20px;border:0;border-radius:20px;font:500 14px system-ui,sans-serif;cursor:pointer;background:' + surface + ';color:' + onSurface;
        root.appendChild(video);
        root.appendChild(cancel);
        document.body.appendChild(root);
        var done = false;
        var onKey = function (e) { if (e.key === 'Escape') close(); };
        var close = function () {
          done = true;
          stream.getTracks().forEach(function (track) { track.stop(); });
          document.removeEventListener('keydown', onKey);
          root.remove();
        };
        cancel.onclick = close;
        document.addEventListener('keydown', onKey);
        var scan = function () {
          if (done) return;
          if (video.readyState < 2) { requestAnimationFrame(scan); return; }
          detector.detect(video).then(function (codes) {
            var code = codes.length ? codes[0].rawValue : '';
            if (done) return;
            if (code) { close(); onResult(code); } else setTimeout(scan, 150);
          }, function () { setTimeout(scan, 300); });
        };
        video.play().then(scan, function () { close(); onUnavailable('camera_error'); });
      }, function (e) {
        onUnavailable(e && e.name === 'NotAllowedError' ? 'camera_denied' : 'no_camera');
      });
    }, function () { onUnavailable('no_camera'); });
  }""",
)
