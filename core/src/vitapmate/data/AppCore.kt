package vitapmate.data

import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import vitapmate.core.AppEvents
import vitapmate.core.Core
import vitapmate.core.ForwardingAction
import vitapmate.core.HandoverStatus
import vitapmate.core.activitySave
import vitapmate.core.obsInit
import vitapmate.core.DevConfig
import vitapmate.core.PlatformCleanup
import vitapmate.core.PlatformConfig
import vitapmate.core.TunableKey
import vitapmate.host.AndroidNetPort
import vitapmate.host.AndroidSecretPort
import vitapmate.host.AndroidSystemPort
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.observability.StateDump
import vitapmate.observability.Unattended
import vitapmate.observability.flow
import vitapmate.platform.AndroidPlatformServices

var accountVersion by mutableIntStateOf(0)

/**
 * Rust's sign-out, which also lets go of what was kept for the student; the app follows Rust's
 * status back to the login screen. Runs on [AppScope], so leaving the screen can't half-finish it.
 */
fun signOut(everywhere: Boolean = false): Job = AppScope.launch {
    Histories.clear()
    TimetablePrefetch.clear()
    coreFlow("sign_out") { core, f ->
        Log.info("ui.settings", "sign out", f, mapOf("everywhere" to "$everywhere"))
        core.signOut(f, everywhere)
    }
}

/** Keeps the app's history small; Rust's `enforce_store_cap` holds the policy. Runs at start and after each sync. */
suspend fun enforceStoreCap(flow: String) = withContext(Dispatchers.IO) {
    attempt { AppCore.await().enforceStoreCap(flow) }
        .onFailure { e -> Log.warn("store", "trim failed: ${e::class.simpleName}", flow) }
}

/** Rust's events that are no state ([AppStore] has that). They arrive on Rust's threads, so each hops to the main thread first. */
private object AppEventsBridge : AppEvents {
    private val main by lazy { Handler(Looper.getMainLooper()) }

    override fun onBackgroundProblem(problem: Problem) {
        main.post { if (problem.toasts) BackgroundProblems.shown.tryEmit(problem) }
    }

    override fun onHandoverStatus(flow: String, requestId: String, status: HandoverStatus) {
        Consent.onHandoverStatus(requestId, status)
    }

    override fun isFlowUnattended(flow: String): Boolean = flow in Unattended.ids
}

suspend fun <T> coreFlow(name: String, block: suspend (Core, String) -> T): T =
    flow(name) { id -> withContext(Dispatchers.IO) { block(AppCore.await(), id) } }

/** The one process-wide [Core], created off the main thread at app start (loads the .so and hands Rust the 4 platform ports). */
object AppCore {
    private val core = CompletableDeferred<Core>()

    private val started = AtomicBoolean(false)
    @Volatile private var systemPort: AndroidSystemPort? = null

    @Volatile var onPlatformCleanup: ((PlatformCleanup) -> Unit)? = null

    fun start(context: Context) {
        // The activity, FCM, WorkManager and widgets each call this, on their own threads.
        if (!started.compareAndSet(false, true)) return
        Log.catchUncaught()
        val app = context.applicationContext
        AndroidPlatformServices.install(app)
        val system = AndroidSystemPort(app) { kind ->
            // The sync job reads the settings Rust just changed, before their push lands.
            if (kind == PlatformCleanup.RESCHEDULE_BACKGROUND_SYNC) Settings.refresh()
            onPlatformCleanup?.invoke(kind)
        }
        systemPort = system
        Inspector.attach(app)
        StateDump.register(app, Settings::snapshot)
        Docs.init(app)
        Gmail.init(app)
        thread(name = "core-init") {
            runCatching {
                // Cold-start .so load and settings.json stay off Main.
                Settings.load(app)
                VtopCookies.init(app.filesDir)
                val dir = app.filesDir.path
                obsInit(app.cacheDir.path)
                // Debuggable builds allow Developer server overrides; never enabled in release.
                val debuggable = app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
                val s = Settings.current
                val engine = s.httpEngine && !s.inspectTraffic && Build.VERSION.SDK_INT >= 34
                Log.info("core", "http transport", fields = mapOf("stack" to if (engine) "httpengine" else "urlconnection"))
                val net = AndroidNetPort(app, useHttpEngine = engine, inspectTraffic = s.inspectTraffic)
                val sideloaded = isSideloaded(app)
                val config = PlatformConfig(
                    dev = DevConfig(s.tunable(TunableKey.SESSION_REUSE).toUInt(), s.tunable(TunableKey.VTOP_TIMEOUT).toUInt(), debuggable, clockShiftMin),
                    deviceLabel = if (Build.MODEL.startsWith(Build.MANUFACTURER, ignoreCase = true)) Build.MODEL else "${Build.MANUFACTURER} ${Build.MODEL}",
                    inviteExempt = sideloaded,
                )
                runBlocking {
                    flow("core_init") { id ->
                        Core(id, dir, app.cacheDir.path, config, net, VtopCookies, AndroidSecretPort, system).also { created ->
                            net.attach(created)
                            created.setEvents(AppEventsBridge)
                            AppStore.follow(created)
                        }
                    }
                }
            }.fold({ created ->
                core.complete(created)
                if (Settings.current.calculatedInsights) TimetablePrefetch.start(created)
            }) { e ->
                Log.error("core", "init failed: $e")
                AppStore.bootFailed("$e")
                core.completeExceptionally(e)
            }
            // Activity history and the 20 MB cap; never in the way of start.
            runCatching {
                activitySave(app.cacheDir.path, Inspector.startedAt)
                runBlocking { flow("store.start") { enforceStoreCap(it) } }
            }.onFailure { Log.warn("store", "start housekeeping failed: ${it::class.simpleName}") }
            leaveOldForwarding()
        }
    }

    /**
     * Rejoins a legacy forwarding address once (no cookie leaves the phone); no-op afterwards.
     */
    fun keepForwarding(then: suspend () -> Unit = {}) {
        AppScope.launch {
            attempt { flow("forwarding.keep") { f -> withContext(Dispatchers.IO) { await().forwardingAction(f, ForwardingAction.KEEP) } } }
                .onFailure { Log.warn("forwarding", "keep failed: ${it::class.simpleName}") }
            then()
        }
    }

    /**
     * Asks Rust (`Core.proveInBackground`) to prove who the student is in the background, handing
     * it the current network facts from [AndroidSystemPort.connectivity]. Rust shows the first-time
     * registration-number sheet when unasked, applies the network and timeout rules, and joins
     * concurrent calls under `RunKey.Proof`.
     */
    fun proveInBackground() {
        val system = systemPort ?: return
        AppScope.launch {
            attempt {
                flow("account.prove_background") { f ->
                    withContext(Dispatchers.IO) { await().proveInBackground(f, system.connectivity()) }
                }
            }.onFailure { Log.info("account", "background proof not done: ${it::class.simpleName}") }
        }
    }

    /**
     * Takes this phone off the forwarding addresses a sign-out (or another student signing in) left
     * behind, in the background; Rust keeps the list until the edge confirms each.
     */
    fun leaveOldForwarding() {
        AppScope.launch {
            attempt { flow("forwarding.leave", unattended = true) { f -> withContext(Dispatchers.IO) { await().forwardingAction(f, ForwardingAction.LEAVE_OLD) } } }
                .onFailure { Log.warn("forwarding", "leave failed: ${it::class.simpleName}") }
        }
    }

    suspend fun await(): Core = core.await()

    @OptIn(ExperimentalCoroutinesApi::class)
    fun ready(): Core? = if (core.isCompleted && !core.isCancelled) runCatching { core.getCompleted() }.getOrNull() else null

    /** Drops non-essential in-memory page caches when Android signals memory pressure or backgrounding. */
    fun trimMemory(background: Boolean) {
        PageMemoryCache.clear()
        TimetablePrefetch.clear()
        if (background) {
            ready()?.let { c ->
                AppScope.launch(Dispatchers.IO) { runCatching { c.trimMemory() } }
            }
        }
    }
}

private const val PLAY_STORE_INSTALLER = "com.android.vending"

/** True when the APK was not installed from Google Play (sideloaded); fails closed on errors. */
private fun isSideloaded(context: Context): Boolean = runCatching {
    val installer = if (Build.VERSION.SDK_INT >= 30) {
        context.packageManager.getInstallSourceInfo(context.packageName).installingPackageName
    } else {
        @Suppress("DEPRECATION")
        context.packageManager.getInstallerPackageName(context.packageName)
    }
    installer != PLAY_STORE_INSTALLER
}.getOrDefault(false)
