@file:OptIn(ExperimentalWasmJsInterop::class)

package vitapmate.ui.system

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import kotlin.js.ExperimentalWasmJsInterop

@Composable
internal actual fun rememberSystemReducedMotion(): Boolean = remember { prefersReducedMotion() }

private fun prefersReducedMotion(): Boolean = js("window.matchMedia('(prefers-reduced-motion: reduce)').matches")
