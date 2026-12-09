package vitapmate.data

import vitapmate.platform.localOffsetMs
import vitapmate.platform.localZoneShortName
import vitapmate.platform.nowMs
import vitapmate.platform.platformClockShiftMin

const val DAY_MS = 86_400_000L

// VTOP's times are India time (fixed UTC+05:30, no DST). "Now" is read in IST too, so the live
// class, countdowns, the now line, widgets and "today" everywhere stay right on a phone set to
// another zone; the agenda then says so (zoneNote).
private const val IST_OFFSET_MS = 19_800_000L

fun epochDayOf(ms: Long): Int = (ms + localOffsetMs(ms)).floorDiv(DAY_MS).toInt()

fun minuteOf(ms: Long): Int = ((ms + localOffsetMs(ms)).mod(DAY_MS) / 60_000L).toInt()

/**
 * Test hook for agents and humans: `adb shell setprop debug.vitapmate.clock_shift_min -540`, then
 * restart the app, moves the timetable's clock 9 h back (live class, countdowns, now line). Read
 * once; 0 when unset. Logged with the agenda days (`clock_shift_min`).
 */
val clockShiftMin: Long = platformClockShiftMin()

private fun shifted(ms: Long) = ms + clockShiftMin * 60_000L

fun clockMs(): Long = shifted(nowMs())

fun istDay(ms: Long): Int = (shifted(ms) + IST_OFFSET_MS).floorDiv(DAY_MS).toInt()

fun istMinute(ms: Long): Int = ((shifted(ms) + IST_OFFSET_MS).mod(DAY_MS) / 60_000L).toInt()

fun istSecond(ms: Long): Int = ((shifted(ms) + IST_OFFSET_MS).mod(DAY_MS) / 1_000L).toInt()

fun zoneNote(ms: Long): String? {
    if (localOffsetMs(ms) == IST_OFFSET_MS) return null
    return "Times are India time (IST), as VTOP gives them. Your phone is on ${localZoneShortName(ms)}."
}
