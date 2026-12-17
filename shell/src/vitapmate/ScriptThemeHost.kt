package vitapmate

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.withContext
import vitapmate.core.ThemeParamVal
import vitapmate.data.AppCore
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.AppTheme
import vitapmate.ui.ScriptThemes
import vitapmate.ui.WornTheme
import vitapmate.ui.scriptBase
import vitapmate.ui.scriptThemeId
import vitapmate.ui.system.LocalThemeRegistry

/**
 * Builds the scripted theme that stands in for the student's pack, when the running script pack has
 * one, and hands it to [AppTheme] through [ScriptThemes]. Rust runs the script off the main thread;
 * until it is built, and whenever it can't be, the pack draws as it always has. A slider moved in
 * Theme Studio builds it again; while one is being built only the latest values wait.
 */
@Composable
internal fun ScriptThemeHost() {
    val registry = LocalThemeRegistry.current
    val config = AppTheme.design.config
    val base = remember(registry, config.presetId, config.surfaceId) { registry.scriptBase(config) }
    val params = rememberUpdatedState(config.params)
    LaunchedEffect(base) {
        val id = base?.scriptThemeId
        if (base == null || id == null) {
            ScriptThemes.worn = null
            return@LaunchedEffect
        }
        val core = AppCore.await()
        val meta = attempt { withContext(Dispatchers.IO) { core.listScriptThemes() } }.getOrNull()?.firstOrNull { it.id == id }
        if (meta == null) {
            ScriptThemes.worn = null
            return@LaunchedEffect
        }
        val keys = meta.params.map { it.key }
        snapshotFlow { keys.mapNotNull { key -> params.value[key]?.let { ThemeParamVal(key, it.toDouble()) } } }
            .distinctUntilChanged()
            .conflate()
            .collect { values ->
                attempt { flow("theme.$id") { withContext(Dispatchers.IO) { core.buildScriptTheme(id, values) } } }
                    .onSuccess { ScriptThemes.worn = WornTheme(base.config, meta.params, it) }
                    .onFailure { Log.warn("ui.theme", "$id not built, the app's own draws: ${it::class.simpleName}") }
            }
    }
}
