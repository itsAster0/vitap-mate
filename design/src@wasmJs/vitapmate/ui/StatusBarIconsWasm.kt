@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import kotlin.js.ExperimentalWasmJsInterop

/** The browser's bar takes `<meta name="theme-color">`: a surface whose brightness matches [dark] icons. */
@Composable
actual fun StatusBarIcons(dark: Boolean) {
    val scheme = MaterialTheme.colorScheme
    val surface = if ((scheme.surface.luminance() > 0.5f) == dark) scheme.surface else scheme.inverseSurface
    val css = "#" + (surface.toArgb() and 0xFFFFFF).toString(16).padStart(6, '0')
    DisposableEffect(css) {
        val previous = themeColor()
        setThemeColor(css)
        onDispose { setThemeColor(previous) }
    }
}

private fun themeColor(): String? = js("document.querySelector('meta[name=theme-color]')?.getAttribute('content') ?? null")

/** Null removes the tag, so the browser goes back to its own colour. */
@Suppress("UnusedParameter") // read by the js() body
private fun setThemeColor(content: String?): Unit = js(
    """{
    let meta = document.querySelector('meta[name=theme-color]');
    if (content == null) {
        if (meta) meta.remove();
        return;
    }
    if (!meta) {
        meta = document.createElement('meta');
        meta.name = 'theme-color';
        document.head.appendChild(meta);
    }
    meta.content = content;
}""",
)
