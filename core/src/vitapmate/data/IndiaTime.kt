package vitapmate.data

import java.util.Date
import java.util.TimeZone

const val DAY_MS = 86_400_000L

// VTOP's times are India time. "Now" is read in IST too, so the live class, countdowns, the
// now line, widgets and "today" everywhere stay right on a phone set to another zone; the
// agenda then says so (zoneNote).
private val IST: TimeZone = TimeZone.getTimeZone("Asia/Kolkata")

private fun localMs(ms: Long, tz: TimeZone): Long = ms + tz.getOffset(ms)

fun epochDayOf(ms: Long): Int = Math.floorDiv(localMs(ms, TimeZone.getDefault()), DAY_MS).toInt()

fun minuteOf(ms: Long): Int = (Math.floorMod(localMs(ms, TimeZone.getDefault()), DAY_MS) / 60_000).toInt()

/**
 * Test hook for agents and humans: `adb shell setprop debug.vitapmate.clock_shift_min -540`, then
 * restart the app, moves the timetable's clock 9 h back (live class, countdowns, now line). Read
 * once; 0 when unset. Logged with the agenda days (`clock_shift_min`).
 */
val clockShiftMin: Long = runCatching {
    Class.forName("android.os.SystemProperties").getMethod("get", String::class.java, String::class.java)
        .invoke(null, "debug.vitapmate.clock_shift_min", "0") as String
}.getOrNull()?.trim()?.toLongOrNull() ?: 0L

private fun shifted(ms: Long) = ms + clockShiftMin * 60_000

fun clockMs(): Long = shifted(System.currentTimeMillis())

fun istDay(ms: Long): Int = Math.floorDiv(localMs(shifted(ms), IST), DAY_MS).toInt()

fun istMinute(ms: Long): Int = (Math.floorMod(localMs(shifted(ms), IST), DAY_MS) / 60_000).toInt()

fun istSecond(ms: Long): Int = (Math.floorMod(localMs(shifted(ms), IST), DAY_MS) / 1000).toInt()

fun zoneNote(ms: Long): String? {
    val local = TimeZone.getDefault()
    if (local.getOffset(ms) == IST.getOffset(ms)) return null
    return "Times are India time (IST), as VTOP gives them. Your phone is on ${local.getDisplayName(local.inDaylightTime(Date(ms)), TimeZone.SHORT)}."
}
