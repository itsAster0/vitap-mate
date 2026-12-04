package vitapmate.data

import kotlin.coroutines.cancellation.CancellationException
import vitapmate.core.ActivityEntry
import vitapmate.core.ActivityRun
import vitapmate.core.TrackEnd

/** Whether this run is still in flight. */
val ActivityEntry.isRunning: Boolean get() = run is ActivityRun.Running

/** Duration in ms once finished; null while running. */
val ActivityEntry.ms: Long?
    get() = when (val r = run) {
        is ActivityRun.Done -> r.ms
        is ActivityRun.Failed -> r.ms
        is ActivityRun.Cancelled -> r.ms
        ActivityRun.Running -> null
    }

/** Failure details when the run failed; null otherwise. */
val ActivityEntry.problem: Problem? get() = (run as? ActivityRun.Failed)?.problem

/**
 * Work that talks to VTOP, for the app bar ("Refreshing attendance…") and its recent-activity
 * sheet. Rust keeps the list (running entries oldest first, then finished newest first) in
 * [AppStore.view.activity]. Each entry is one flow, so "Details" opens it in the Inspector.
 */
object Activity {
    /** Rust's live activity list (running entries first, then finished); Compose state. */
    val entries: List<ActivityEntry> get() = AppStore.view.activity

    /** The latest finished run, if any. */
    val latestFinished: ActivityEntry? get() = entries.firstOrNull { !it.isRunning }

    /** The latest finished run failed because the phone is offline. */
    val offline: Boolean get() = latestFinished?.problem?.kind == ProblemKind.OFFLINE

    /** Runs [block] as [label] (e.g. "Refreshing calendar") in [flow]; a failure is recorded and rethrown. */
    suspend fun <T> track(label: String, flow: String, block: suspend () -> T): T {
        val core = AppCore.await()
        val id = core.trackStart(flow, label)
        return try {
            block().also { core.trackEnd(flow, id, TrackEnd.Done) }
        } catch (e: CancellationException) {
            core.trackEnd(flow, id, TrackEnd.Cancelled)
            throw e
        } catch (e: Throwable) {
            core.trackEnd(flow, id, TrackEnd.Failed(problemOf(e, flow)))
            throw e
        }
    }

    /** For the state dump. */
    fun snapshot(): Map<String, Any?> {
        val all = entries
        return mapOf(
            "running" to all.filter { it.isRunning }.map { it.label },
            "recent" to all.filterNot { it.isRunning }.take(5).map {
                mapOf("label" to it.label, "ms" to it.ms, "problem" to it.problem?.kind?.name, "flow" to it.flow)
            },
        )
    }
}
