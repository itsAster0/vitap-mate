package vitapmate.features.developer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import platform.Foundation.NSCachesDirectory
import platform.Foundation.NSSearchPathForDirectoriesInDomains
import platform.Foundation.NSUserDomainMask
import vitapmate.data.Activity
import vitapmate.data.attempt
import vitapmate.host.IosCookiePort
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.platform.Platform
import vitapmate.platform.fileExists
import vitapmate.platform.nowMs
import vitapmate.platform.writeFileBytes
import vitapmate.ui.ToastTone
import vitapmate.ui.showToast

internal actual fun clearWebViewCookies() = IosCookiePort.clear()

internal actual suspend fun exportLogsPath(): String? = attempt {
    withContext(Dispatchers.IO) {
        runCatching { Inspector.exportFile().path }
            .getOrElse { "${iosCacheDir()}/logs/app.jsonl".takeIf(::fileExists) }
    }
}.getOrElse {
    Log.error("ui.inspector", "export failed: $it")
    null
}

@Composable
internal actual fun rememberStateDumpAction(): () -> Unit {
    val scope = rememberCoroutineScope()
    return remember(scope) {
        {
            scope.launch {
                val path = "${iosCacheDir()}/state.json"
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
                    withContext(Dispatchers.IO) { writeFileBytes(path, text.encodeToByteArray()) }
                    Log.info("state", "state dumped", fields = mapOf("path" to path, "bytes" to "${text.length}"))
                    Platform.actions.shareFile(path, "application/json", "State dump")
                }.onFailure { err ->
                    Log.error("state", "state dump failed: $err")
                    showToast("State dump failed", err.message.orEmpty().ifBlank { "Couldn't write state.json." }, tone = ToastTone.Error)
                }
            }
        }
    }
}

private fun iosCacheDir(): String =
    NSSearchPathForDirectoriesInDomains(NSCachesDirectory, NSUserDomainMask, true).first() as String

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
