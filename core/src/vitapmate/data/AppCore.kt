package vitapmate.data

import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import vitapmate.core.AppEvents
import vitapmate.core.Core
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

/** Bumped when the saved account changes (Account, Developer): Settings reads the username again. */
var accountVersion by mutableIntStateOf(0)

/**
 * Rust's sign-out, which also lets go of what was kept for the student; the app follows Rust's
 * status back to the login screen. Runs on [AppScope], so leaving the screen can't half-finish it.
 */
fun signOut(everywhere: Boolean = false) {
    AppScope.launch {
        coreFlow("sign_out") { core, f ->
            Log.info("ui.settings", "sign out", f, mapOf("everywhere" to "$everywhere"))
            core.signOut(f, everywhere)
        }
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

/** [block] with the [Core] on [Dispatchers.IO], in flow [name] (its id is [block]'s second argument). */
suspend fun <T> coreFlow(name: String, block: suspend (Core, String) -> T): T =
    flow(name) { id -> withContext(Dispatchers.IO) { block(AppCore.await(), id) } }

/** The one process-wide [Core], created off the main thread at app start (loads the .so and hands Rust the 4 platform ports). */
object AppCore {
    private val core = CompletableDeferred<Core>()

    private val started = AtomicBoolean(false)
    @Volatile private var systemPort: AndroidSystemPort? = null

    /** The app's part of what Rust asks of the platform ([PlatformCleanup]), past the core's own. */
    @Volatile var onPlatformCleanup: ((PlatformCleanup) -> Unit)? = null

    /**
     * Starts creating the core, attaches the Inspector to the log files and, in debuggable
     * builds, registers the state dump (`vitapmate.DUMP`); later calls do nothing.
     */
    fun start(context: Context) {
        // The activity, FCM, WorkManager and widgets each call this, on their own threads.
        if (!started.compareAndSet(false, true)) return
        Settings.load(context)
        Log.catchUncaught()
        val app = context.applicationContext
        val system = AndroidSystemPort(app) { kind ->
            if (kind == PlatformCleanup.STUDENT_FORGOTTEN) Gmail.forgotten()
            // The sync job reads the settings Rust just changed, before their push lands.
            if (kind == PlatformCleanup.RESCHEDULE_BACKGROUND_SYNC) Settings.refresh()
            onPlatformCleanup?.invoke(kind)
        }
        systemPort = system
        Inspector.attach(app)
        StateDump.register(app, Settings::snapshot)
        Docs.init(app)
        Gmail.init(app)
        val dir = context.filesDir.path
        thread(name = "core-init") {
            runCatching {
                // Logs, the change inbox and Activity history live in the cache folder, which
                // the student can clear; older versions kept them in files/.
                File(app.filesDir, "logs").deleteRecursively()
                for (name in listOf("changes.json", "activity.jsonl")) {
                    val old = File(app.filesDir, name)
                    if (old.exists() && !File(app.cacheDir, name).exists()) old.renameTo(File(app.cacheDir, name)) else old.delete()
                }
                obsInit(app.cacheDir.path)
                // Debuggable: Developer → Chat's servers may apply (never in a release build).
                val debuggable = app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
                val s = Settings.current
                val engine = s.httpEngine && !s.inspectTraffic && Build.VERSION.SDK_INT >= 34
                Log.info("core", "http transport", fields = mapOf("stack" to if (engine) "httpengine" else "urlconnection"))
                val net = AndroidNetPort(app, useHttpEngine = engine, inspectTraffic = s.inspectTraffic)
                val config = PlatformConfig(
                    dev = DevConfig(s.tunable(TunableKey.SESSION_REUSE).toUInt(), s.tunable(TunableKey.VTOP_TIMEOUT).toUInt(), debuggable, clockShiftMin),
                    deviceLabel = if (Build.MODEL.startsWith(Build.MANUFACTURER, ignoreCase = true)) Build.MODEL else "${Build.MANUFACTURER} ${Build.MODEL}",
                )
                runBlocking {
                    flow("core_init") { id ->
                        Core(id, dir, app.cacheDir.path, config, net, VtopCookies, AndroidSecretPort, system).also { created ->
                            net.attach(created)
                            created.setEvents(AppEventsBridge)
                            AppStore.follow(created)
                            runCatching { Gmail.load(created, id) }
                                .onFailure { Log.warn("core.gmail", "load failed: ${it::class.simpleName}") }
                        }
                    }
                }
            }.fold(core::complete) { e ->
                Log.error("core", "init failed: $e")
                AppStore.bootFailed("$e")
                core.completeExceptionally(e)
            }
            // History kept past the log roll-over, then the 20 MB cap; never in the way of start.
            runCatching {
                activitySave(app.cacheDir.path, Inspector.startedAt)
                runBlocking { flow("store.start") { enforceStoreCap(it) } }
            }.onFailure { Log.warn("store", "start housekeeping failed: ${it::class.simpleName}") }
            leaveOldForwarding()
        }
    }

    /**
     * Rejoins a forwarding address kept from before backend v3, so forwarded OTPs keep coming
     * after the update. Rust proves the student once (no cookie leaves the phone) and does
     * nothing after that, so it runs whenever the app is signed in.
     */
    fun keepForwarding(then: suspend () -> Unit = {}) {
        AppScope.launch {
            attempt { flow("forwarding.keep") { f -> withContext(Dispatchers.IO) { await().keepForwarding(f) } } }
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
            attempt { flow("forwarding.leave", unattended = true) { f -> withContext(Dispatchers.IO) { await().leaveOldForwarding(f) } } }
                .onFailure { Log.warn("forwarding", "leave failed: ${it::class.simpleName}") }
        }
    }

    /** The core, once created; throws what creating it threw. */
    suspend fun await(): Core = core.await()

    /** The core if it is up now, for reads that can't wait; null before (or if creating it failed). */
    @OptIn(ExperimentalCoroutinesApi::class)
    fun ready(): Core? = if (core.isCompleted && !core.isCancelled) runCatching { core.getCompleted() }.getOrNull() else null
}
