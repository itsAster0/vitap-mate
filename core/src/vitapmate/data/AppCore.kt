package vitapmate.data

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import kotlin.concurrent.Volatile
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.IO
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.AppEvents
import vitapmate.core.Core
import vitapmate.core.ForwardingAction
import vitapmate.core.HandoverStatus
import vitapmate.core.activitySave
import vitapmate.core.PlatformCleanup
import vitapmate.core.SystemPort
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.observability.Unattended
import vitapmate.observability.flow
import vitapmate.platform.AtomicFlag
import vitapmate.platform.postMain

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
    override fun onBackgroundProblem(problem: Problem) {
        postMain { if (problem.toasts) BackgroundProblems.shown.tryEmit(problem) }
    }

    override fun onHandoverStatus(flow: String, requestId: String, status: HandoverStatus) {
        Consent.onHandoverStatus(requestId, status)
    }

    override fun isFlowUnattended(flow: String): Boolean = flow in Unattended.ids
}

suspend fun <T> coreFlow(name: String, block: suspend (Core, String) -> T): T =
    flow(name) { id -> withContext(Dispatchers.IO) { block(AppCore.await(), id) } }

/**
 * The one process-wide [Core], created off the main thread at app start (Rust gets the 4 platform
 * ports): `AppCore.start(context)` on Android, `AppCore.startIos()` on iOS.
 */
expect object AppCore : CoreHolder

/** What [AppCore] does on both platforms. */
abstract class CoreHolder internal constructor() {
    private val core = CompletableDeferred<Core>()
    private val started = AtomicFlag(false)

    @Volatile internal var systemPort: SystemPort? = null

    @Volatile var onPlatformCleanup: ((PlatformCleanup) -> Unit)? = null

    /** True for the first caller only: the activity, FCM, WorkManager and widgets each start it, on their own threads. */
    internal fun firstStart(): Boolean = started.compareAndSet(false, true)

    internal fun cleanUp(kind: PlatformCleanup) {
        // The sync job reads the settings Rust just changed, before their push lands.
        if (kind == PlatformCleanup.RESCHEDULE_BACKGROUND_SYNC) Settings.refresh()
        onPlatformCleanup?.invoke(kind)
    }

    /** Publishes the [Core] that [open] makes (or its failure), then does the start's housekeeping. Off the main thread. */
    internal suspend fun boot(cacheDir: String, open: suspend () -> Core) {
        runCatching { open() }.fold({ created ->
            core.complete(created)
            if (Settings.current.calculatedInsights) TimetablePrefetch.start(created)
        }) { e ->
            Log.error("core", "init failed: $e")
            AppStore.bootFailed("$e")
            core.completeExceptionally(e)
        }
        // Activity history and the 20 MB cap; never in the way of start.
        runCatching {
            activitySave(cacheDir, Inspector.startedAt)
            flow("store.start") { enforceStoreCap(it) }
        }.onFailure { Log.warn("store", "start housekeeping failed: ${it::class.simpleName}") }
        leaveOldForwarding()
    }

    /** Makes the [Core] in its flow and follows what it pushes. */
    internal suspend fun create(make: (flow: String) -> Core): Core = flow("core_init") { id ->
        make(id).also { created ->
            created.setEvents(AppEventsBridge)
            AppStore.follow(created)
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
     * it the current network facts from [SystemPort.connectivity]. Rust shows the first-time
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
