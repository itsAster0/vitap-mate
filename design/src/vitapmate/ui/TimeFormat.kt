package vitapmate.ui

import android.text.format.DateFormat
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import java.text.SimpleDateFormat
import java.time.Month
import java.time.format.TextStyle
import java.util.Calendar
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlinx.coroutines.delay
import vitapmate.data.DAY_MS
import vitapmate.data.Foreground

// Dates are local epoch days (no java.time on minSdk 24); times are minutes since midnight.

fun isoWeekday(day: Int): Int = Math.floorMod(day + 3, 7) + 1

fun mondayOf(day: Int): Int = day - isoWeekday(day) + 1

private val utcZone = TimeZone.getTimeZone("UTC")
private val dayFormats = ThreadLocal<HashMap<String, SimpleDateFormat>>()

fun formatDay(day: Int, pattern: String): String {
    val map = dayFormats.get() ?: HashMap<String, SimpleDateFormat>().also(dayFormats::set)
    val fmt = map.getOrPut(pattern) { SimpleDateFormat(pattern, Locale.US).apply { timeZone = utcZone } }
    return fmt.format(Date(day * DAY_MS))
}

@Composable
fun is24Hour(): Boolean = DateFormat.is24HourFormat(LocalContext.current)

fun clock(minutes: Int, h24: Boolean): String {
    val h = minutes / 60
    val m = minutes % 60
    if (h24) return "%02d:%02d".format(h, m)
    return "${if (h % 12 == 0) 12 else h % 12}:%02d ${if (h >= 12) "PM" else "AM"}".format(m)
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

fun monthName(month: Int): String = Month.of(month.coerceIn(1, 12)).getDisplayName(TextStyle.FULL, Locale.US)

fun dayOfMonth(day: Int): Int = formatDay(day, "d").toInt()

fun ago(at: Long, nowMs: Long = System.currentTimeMillis(), seconds: Boolean = false): String =
    agoMs(at * 1000, nowMs, seconds)

fun agoMs(atMs: Long, nowMs: Long = System.currentTimeMillis(), seconds: Boolean = false): String {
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
    fun day(ms: Long) = Calendar.getInstance().apply {
        timeInMillis = ms
        set(Calendar.HOUR_OF_DAY, 12) // noon, so DST shifts don't change the day count
        set(Calendar.MINUTE, 0)
    }
    val a = day(then)
    val b = day(now)
    val days = Math.round((b.timeInMillis - a.timeInMillis) / 86_400_000.0)
    fun fmt(pattern: String) = SimpleDateFormat(pattern, Locale.US).format(Date(then))
    return when {
        days == 0L -> "today ${fmt("h:mm a")}"
        days == 1L -> "yesterday ${fmt("h:mm a")}"
        a.get(Calendar.YEAR) == b.get(Calendar.YEAR) -> fmt("d MMM")
        else -> fmt("d MMM y")
    }
}

/** "46 ms", "8.4 s", "27 s", "2m 5s". */
fun durationText(ms: Long): String = when {
    ms < 1_000 -> "${ms.coerceAtLeast(0)} ms"
    ms < 10_000 -> "%.1f s".format(Locale.US, ms / 1000.0)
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
    produceState(System.currentTimeMillis(), periodMs, Foreground.resumes, refreshKey) {
        value = System.currentTimeMillis()
        while (true) {
            val target = nextTickMs(System.currentTimeMillis(), periodMs)
            while (true) {
                val remaining = target - System.currentTimeMillis()
                if (remaining <= 0L) break
                delay(remaining)
            }
            value = System.currentTimeMillis()
        }
    }

internal fun nextTickMs(nowMs: Long, periodMs: Long): Long =
    (Math.floorDiv(nowMs, periodMs) + 1L) * periodMs
