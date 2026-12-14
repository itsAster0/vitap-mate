@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.login

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.window.DialogProperties
import vitapmate.observability.Log

/** The browser's file picker; the file is read into memory as it is picked, as a page gets no path to it. */
@Composable
internal actual fun rememberJsonFilePicker(onPicked: (ByteArray?) -> Unit): () -> Unit {
    val currentOnPicked by rememberUpdatedState(onPicked)
    return remember {
        {
            pickFile("application/json,text/plain,.json") { picked, data ->
                when {
                    !picked -> Unit
                    data == null -> {
                        Log.warn("ui.gmail", "client file unreadable")
                        currentOnPicked(null)
                    }
                    else -> currentOnPicked(ByteArray(data.length) { data[it].code.toByte() })
                }
            }
        }
    }
}

/** A new tab; when the browser blocks it, the link is copied instead. */
@Composable
internal actual fun rememberBrowserOpener(): (String) -> Boolean = remember {
    { url ->
        val opened = openTab(url)
        if (!opened) copy("Link (pop-up blocked)", url)
        opened
    }
}

internal actual fun fullScreenDialogProperties(): DialogProperties =
    DialogProperties(usePlatformDefaultWidth = false)

@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun openTab(url: String): Boolean = js(
    """{
    var tab = window.open(url, '_blank');
    if (!tab) return false;
    tab.opener = null;
    return true;
  }""",
)

/**
 * Opens the browser's file picker for [accept]. [onPicked] gets whether a file was picked, and its
 * bytes as a binary string (one char per byte), or null when it couldn't be read.
 */
@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun pickFile(accept: String, onPicked: (Boolean, String?) -> Unit): Unit = js(
    """{
    var input = document.createElement('input');
    input.type = 'file';
    input.accept = accept;
    input.style.display = 'none';
    var settled = false;
    var finish = function (picked, data) {
      if (settled) return;
      settled = true;
      input.remove();
      onPicked(picked, data);
    };
    input.addEventListener('cancel', function () { finish(false, null); });
    input.addEventListener('change', function () {
      var file = input.files && input.files[0];
      if (!file) { finish(false, null); return; }
      file.arrayBuffer().then(function (buffer) {
        var bytes = new Uint8Array(buffer);
        var parts = [];
        for (var i = 0; i < bytes.length; i += 0x8000) parts.push(String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000)));
        finish(true, parts.join(''));
      }, function () { finish(true, null); });
    });
    document.body.appendChild(input);
    input.click();
  }""",
)
