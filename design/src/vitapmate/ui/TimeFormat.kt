package vitapmate.ui

import androidx.compose.runtime.*
import kotlinx.coroutines.delay
import vitapmate.data.DAY_MS
import vitapmate.data.Foreground
import vitapmate.platform.is24HourClock
import vitapmate.platform.localOffsetMs
import vitapmate.platform.nowMs

// Dates are local epoch days; times are minutes since midnight.

private val WEEKDAYS_SHORT = arrayOf("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")
private val WEEKDAYS_FULL = arrayOf("Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday")
private val MONTHS_SHORT = arrayOf("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
private val MONTHS_FULL = arrayOf(
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
)

private data class CivilDate(val year: Int, val month: Int, val day: Int)

// Howard Hinnant's civil_from_days: exact proleptic Gregorian conversion from Unix epoch day.
private fun civilFromDays(epochDay: Int): CivilDate {
    val z = epochDay.toLong() + 719468L
    val era = (if (z >= 0) z else z - 146096L) / 146097L
    val doe = z - era * 146097L
    val yoe = (doe - doe / 1460L + doe / 36524L - doe / 146096L) / 365L
    val y = yoe + era * 400L
    val doy = doe - (365L * yoe + yoe / 4L - yoe / 100L)
    val mp = (5L * doy + 2L) / 153L
    val d = doy - (153L * mp + 2L) / 5L + 1L
    val m = mp + if (mp < 10L) 3L else -9L
    val year = y + if (m <= 2L) 1L else 0L
    return CivilDate(year.toInt(), m.toInt(), d.toInt())
}

private fun pad2(n: Int): String = if (n in 0..9) "0$n" else "$n"

fun isoWeekday(day: Int): Int = (day + 3).mod(7) + 1

fun mondayOf(day: Int): Int = day - isoWeekday(day) + 1

fun formatDay(day: Int, pattern: String): String {
    val date = civilFromDays(day)
    val wd = isoWeekday(day)
    val out = StringBuilder(pattern.length + 8)
    var i = 0
    while (i < pattern.length) {
        val c = pattern[i]
        if (c == '\'') {
            i++
            if (i < pattern.length && pattern[i] == '\'') {
                out.append('\'')
                i++
            } else {
                while (i < pattern.length) {
                    if (pattern[i] == '\'') {
                        if (i + 1 < pattern.length && pattern[i + 1] == '\'') {
                            out.append('\'')
                            i += 2
                        } else {
                            i++
                            break
                        }
                    } else {
                        out.append(pattern[i++])
                    }
                }
            }
            continue
        }
        if (c == 'y' || c == 'M' || c == 'd' || c == 'E') {
            var count = 1
            while (i + count < pattern.length && pattern[i + count] == c) count++
            when (c) {
                'y' -> {
                    val yStr = if (count == 2) pad2(date.year.mod(100)) else date.year.toString().padStart(count, '0')
                    out.append(yStr)
                }
                'M' -> out.append(
                    when {
                        count == 1 -> date.month.toString()
                        count == 2 -> pad2(date.month)
                        count == 3 -> MONTHS_SHORT[date.month - 1]
                        else -> MONTHS_FULL[date.month - 1]
                    },
                )
                'd' -> out.append(if (count == 1) date.day.toString() else pad2(date.day))
                'E' -> out.append(if (count >= 4) WEEKDAYS_FULL[wd - 1] else WEEKDAYS_SHORT[wd - 1])
            }
            i += count
        } else {
            out.append(c)
            i++
        }
    }
    return out.toString()
}

@Composable
fun is24Hour(): Boolean = is24HourClock()

fun clock(minutes: Int, h24: Boolean): String {
    val h = minutes / 60
    val m = minutes % 60
    if (h24) return "${pad2(h)}:${pad2(m)}"
    return "${if (h % 12 == 0) 12 else h % 12}:${pad2(m)} ${if (h >= 12) "PM" else "AM"}"
}

fun formatMinutes(minutes: Int): String {
    val h = minutes / 60
    val m = minutes % 60
    return listOfNotNull(if (h > 0) "$h hr" else null, if (m > 0 || h == 0) "$m min" else null).joinToString(" ")
}

fun compactMinutes(minutes: Int): String {
    val h = minutes / 60
    val m = minutes % 60
    return if (h == 0) "${m}m" else if (m == 0) "${h}h" else "${h}h ${m}m"
}

fun monthName(month: Int): String = MONTHS_FULL[month.coerceIn(1, 12) - 1]

fun dayOfMonth(day: Int): Int = civilFromDays(day).day

fun firstOfMonth(day: Int): Int = day - dayOfMonth(day) + 1

/** The length of the month that starts on [first]. */
fun daysInMonth(first: Int): Int = firstOfMonth(first + 31) - first

fun ago(at: Long, nowMs: Long = nowMs(), seconds: Boolean = false): String =
    agoMs(at * 1000, nowMs, seconds)

fun agoMs(atMs: Long, nowMs: Long = nowMs(), seconds: Boolean = false): String {
    val s = ((nowMs - atMs) / 1000).coerceAtLeast(0)
    return when {
        s < 60 -> if (seconds) "$s s ago" else "just now"
        s < 3_600 -> "${s / 60} min ago"
        s < 86_400 -> "${s / 3_600} h ago"
        else -> "${s / 86_400} d ago"
    }
}

fun relativeTime(then: Long, now: Long): String {
    if (now - then < 12 * 3_600_000L) return agoMs(then, now)
    val thenLocal = then + localOffsetMs(then)
    val nowLocal = now + localOffsetMs(now)
    val thenDay = thenLocal.floorDiv(DAY_MS).toInt()
    val nowDay = nowLocal.floorDiv(DAY_MS).toInt()
    val days = nowDay - thenDay
    val thenMinute = (thenLocal.mod(DAY_MS) / 60_000L).toInt()
    return when {
        days == 0 -> "today ${clock(thenMinute, h24 = false)}"
        days == 1 -> "yesterday ${clock(thenMinute, h24 = false)}"
        civilFromDays(thenDay).year == civilFromDays(nowDay).year -> formatDay(thenDay, "d MMM")
        else -> formatDay(thenDay, "d MMM y")
    }
}

/** "46 ms", "8.4 s", "27 s", "2m 5s". */
fun durationText(ms: Long): String = when {
    ms < 1_000 -> "${ms.coerceAtLeast(0)} ms"
    ms < 10_000 -> {
        val tenths = (ms + 50L) / 100L
        "${tenths / 10}.${tenths % 10} s"
    }
    ms < 60_000 -> "${ms / 1000} s"
    else -> "${ms / 60_000}m ${ms % 60_000 / 1000}s"
}

fun dayLabel(day: Int, today: Int): String = when (day - today) {
    1 -> "Tomorrow"
    in 2..6 -> formatDay(day, "EEEE")
    else -> formatDay(day, "EEE d MMM")
}

/** Wall clock in ms, ticking on each [periodMs] boundary (minute: status; second: countdowns). */
@Composable
fun rememberNow(periodMs: Long = 60_000, refreshKey: Any? = null): State<Long> =
    produceState(nowMs(), periodMs, Foreground.resumes, refreshKey) {
        value = nowMs()
        while (true) {
            val target = nextTickMs(nowMs(), periodMs)
            while (true) {
                val remaining = target - nowMs()
                if (remaining <= 0L) break
                delay(remaining)
            }
            value = nowMs()
        }
    }

internal fun nextTickMs(nowMs: Long, periodMs: Long): Long =
    (nowMs.floorDiv(periodMs) + 1L) * periodMs
