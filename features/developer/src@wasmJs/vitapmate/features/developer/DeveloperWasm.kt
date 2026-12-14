@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.features.developer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import vitapmate.data.Activity
import vitapmate.data.attempt
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.platform.nowMs
import vitapmate.platform.readFileBytes
import vitapmate.ui.ToastTone
import vitapmate.ui.showToast

/** There is no in-app web view: VTOP opens in its own browser tab, whose cookies the browser keeps. */
internal actual fun clearWebViewCookies() = Unit

/**
 * Saves the log to the browser's downloads, as a page has no share sheet for files everywhere.
 * Null, so [shareLogs] has nothing left to share.
 */
internal actual suspend fun exportLogsPath(): String? {
    attempt {
        val bytes = readFileBytes(Inspector.exportFile().path) ?: error("no log yet")
        downloadText(bytes.decodeToString(), "vitapmate-log-${nowMs()}.jsonl", "application/x-ndjson")
        showToast("Log saved", "It's in your browser's downloads.", tone = ToastTone.Success)
    }.onFailure {
        Log.error("ui.inspector", "export failed: $it")
        showToast("Couldn't save the log", it.message.orEmpty().ifBlank { "Please try again." }, tone = ToastTone.Error)
    }
    return null
}

@Composable
internal actual fun rememberStateDumpAction(): () -> Unit {
    val scope = rememberCoroutineScope()
    return remember(scope) {
        {
            scope.launch {
                attempt {
                    val registry = StateRegistry.snapshot()
                    val payload = mapOf(
                        "t" to nowMs(),
                        "route" to registry["route"],
                        "activity" to Activity.snapshot(),
                        "pages" to registry.filterKeys { it.startsWith("page.") }.mapKeys { it.key.removePrefix("page.") },
                        "reported" to registry.filterKeys { it != "route" && !it.startsWith("page.") },
                    )
                    val text = encodeJson(payload)
                    downloadText(text, "state.json", "application/json")
                    Log.info("state", "state dumped", fields = mapOf("bytes" to "${text.length}"))
                }.onFailure { err ->
                    Log.error("state", "state dump failed: $err")
                    showToast("State dump failed", err.message.orEmpty().ifBlank { "Couldn't write state.json." }, tone = ToastTone.Error)
                }
            }
        }
    }
}

// Same JSON as iOS's dump, so `mise run state` readers handle both.
private fun encodeJson(value: Any?, indent: Int = 0): String {
    val pad = "  ".repeat(indent)
    val childPad = "  ".repeat(indent + 1)
    return when (value) {
        null -> "null"
        is Boolean, is Number -> value.toString()
        is String -> buildString(value.length + 2) {
            append('"')
            for (ch in value) {
                when (ch) {
                    '\\' -> append("\\\\")
                    '"' -> append("\\\"")
                    '\n' -> append("\\n")
                    '\r' -> append("\\r")
                    '\t' -> append("\\t")
                    else -> if (ch.code < 0x20) append("\\u${ch.code.toString(16).padStart(4, '0')}") else append(ch)
                }
            }
            append('"')
        }
        is Map<*, *> -> if (value.isEmpty()) "{}" else value.entries.joinToString(
            separator = ",\n",
            prefix = "{\n",
            postfix = "\n$pad}",
        ) { (k, v) -> "$childPad${encodeJson(k.toString())}: ${encodeJson(v, indent + 1)}" }
        is Iterable<*> -> {
            val items = value.toList()
            if (items.isEmpty()) "[]" else items.joinToString(
                separator = ",\n",
                prefix = "[\n",
                postfix = "\n$pad]",
            ) { item -> "$childPad${encodeJson(item, indent + 1)}" }
        }
        else -> encodeJson(value.toString())
    }
}

/** A text file in the browser's downloads, through a Blob link. */
@Suppress("UnusedParameter") // The JavaScript body reads them.
private fun downloadText(text: String, name: String, mime: String): Unit = js(
    """{
    var url = URL.createObjectURL(new Blob([text], { type: mime }));
    var link = document.createElement('a');
    link.href = url;
    link.download = name;
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(function () { URL.revokeObjectURL(url); }, 60000);
  }""",
)
