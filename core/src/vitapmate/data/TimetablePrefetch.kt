package vitapmate.data

import kotlin.concurrent.Volatile
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import vitapmate.core.AttendanceCourse
import vitapmate.core.Core
import vitapmate.core.TimetableDay
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.platform.nowMs

data class TimetableExtraData(
    val days: List<TimetableDay>,
    val attendance: List<AttendanceCourse>,
)

/**
 * Cold-start prefetch of the current IST week's timetable agenda and cached attendance.
 * Launched right after [Core] is created so [TimetableScreen] mounts with data already in memory
 * instead of flashing a skeleton.
 */
object TimetablePrefetch {
    const val WINDOW = 42
    const val MIN_DAYS = 14

    private class Entry(val from: Int, val deferred: CompletableDeferred<TimetableExtraData?>)

    @Volatile private var current: Entry? = null

    fun start(core: Core) {
        val today = istDay(nowMs())
        val from = today - (today + 3).mod(7)
        val deferred = CompletableDeferred<TimetableExtraData?>()
        val entry = Entry(from, deferred)
        current = entry
        AppScope.launch(Dispatchers.IO) {
            val result = runCatching {
                flow("timetable.days") { id ->
                    val days = attempt { core.timetableDays(id, from, WINDOW) }.getOrNull()
                        ?.takeIf { it.size >= MIN_DAYS }
                        ?: return@flow null
                    val attendance = runCatching { core.cachedAttendance(id)?.courses.orEmpty() }
                        .getOrDefault(emptyList())
                    Log.info(
                        "ui.timetable",
                        "days",
                        id,
                        mapOf(
                            "from" to "$from",
                            "days" to "${days.size}",
                            "attendance" to "${attendance.size}",
                            "prefetch" to "true",
                            "zone_note" to "${zoneNote(nowMs()) != null}",
                            "clock_shift_min" to "$clockShiftMin",
                        ),
                    )
                    TimetableExtraData(days, attendance)
                }
            }.getOrNull()
            deferred.complete(result)
            if (result == null && current === entry) current = null
        }
    }

    /** Atomically returns and clears the prefetched week synchronously if it already completed for [from]. */
    @OptIn(ExperimentalCoroutinesApi::class)
    fun takeIfReady(from: Int): TimetableExtraData? {
        val e = current ?: return null
        if (e.from != from) {
            current = null
            return null
        }
        if (!e.deferred.isCompleted) return null
        current = null
        return runCatching { e.deferred.getCompleted() }.getOrNull()
    }

    /** Awaits and clears a matching in-flight or completed prefetch for [from], once. */
    suspend fun consume(from: Int): TimetableExtraData? {
        val e = current ?: return null
        current = null
        if (e.from != from) return null
        return e.deferred.await()
    }

    fun clear() {
        current = null
    }
}
