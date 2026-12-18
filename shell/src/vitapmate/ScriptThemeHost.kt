package vitapmate

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.withContext
import vitapmate.core.PackStatusView
import vitapmate.core.ThemeEnv
import vitapmate.core.ThemeParamVal
import vitapmate.data.AppCore
import vitapmate.data.Foreground
import vitapmate.data.Settings
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.AppTheme
import vitapmate.ui.ScriptThemes
import vitapmate.ui.WornTheme
import vitapmate.ui.scriptBase
import vitapmate.ui.scriptThemeId
import vitapmate.ui.system.LocalThemeRegistry
import vitapmate.ui.system.isReducedMotion

// A pack installed or hot-reloaded while the app is open shows within this long.
private const val PACK_CHECK_MS = 5_000L

/**
 * The active script pack status, refreshed on resume and periodically while the app is in front
 * so OTA swaps, rollbacks and Safe Mode toggles take effect live without restarting.
 */
@Composable
internal fun rememberScriptPackStatus(onFailure: () -> Unit = {}): PackStatusView? = produceState<PackStatusView?>(null, Foreground.resumes) {
    val core = AppCore.await()
    // In the background nothing is drawn: the next resume asks again.
    do {
        attempt { withContext(Dispatchers.IO) { core.scriptPackStatus() } }
            .onSuccess { value = it }
            .onFailure {
                onFailure()
                Log.warn("ui.shell", "scriptPackStatus failed: ${it::class.simpleName}: ${it.message}")
            }
        delay(PACK_CHECK_MS)
    } while (Foreground.shown)
}.value

/**
 * The script pack in use, as a key that changes when another is installed, rolled back or put in
 * safe mode; null until it is known.
 */
@Composable
internal fun rememberScriptPack(): String? = rememberScriptPackStatus()?.let { "${it.version}:${it.sha256Short}:${it.safeMode}" }

/**
 * Builds the scripted theme that stands in for the student's pack, when the running script pack has
 * one, and hands it to [AppTheme] through [ScriptThemes]. Rust runs the script off the main thread;
 * until it is built, and whenever it can't be, the pack draws as it always has. It is built again
 * for light or dark, a black background, reduced motion and each new script pack; a slider moved in
 * Theme Studio builds it again too, and while one is being built only the latest values wait.
 */
@Composable
internal fun ScriptThemeHost() {
    val registry = LocalThemeRegistry.current
    val config = AppTheme.design.config
    val base = remember(registry, config.presetId, config.surfaceId) { registry.scriptBase(config) }
    val params = rememberUpdatedState(config.params)
    val dark = AppTheme.colors.dark
    val pureBlack = Settings.current.pureBlack
    val reducedMotion = isReducedMotion()
    val pack = rememberScriptPack()
    LaunchedEffect(base, dark, pureBlack, reducedMotion, pack) {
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
        val env = ThemeEnv(dark, pureBlack, reducedMotion)
        val keys = meta.params.map { it.key }
        snapshotFlow { keys.mapNotNull { key -> params.value[key]?.let { ThemeParamVal(key, it.toDouble()) } } }
            .distinctUntilChanged()
            .conflate()
            .collect { values ->
                attempt { flow("theme.$id") { withContext(Dispatchers.IO) { core.buildScriptTheme(id, values, env) } } }
                    .onSuccess { ScriptThemes.worn = WornTheme(base.config, meta.params, it) }
                    .onFailure { Log.warn("ui.theme", "$id not built, the app's own draws: ${it::class.simpleName}") }
            }
    }
}
