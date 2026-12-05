package vitapmate.ui

import android.text.format.DateFormat
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import java.text.SimpleDateFormat
import java.time.Month
import java.time.format.TextStyle
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlinx.coroutines.delay
import vitapmate.data.DAY_MS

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

fun ago(at: Long): String {
    val s = System.currentTimeMillis() / 1000 - at
    return when {
        s < 60 -> "just now"
        s < 3600 -> "${s / 60} min ago"
        s < 86_400 -> "${s / 3600} h ago"
        else -> "${s / 86_400} d ago"
    }
}

fun dayLabel(day: Int, today: Int): String = when (day - today) {
    1 -> "Tomorrow"
    in 2..6 -> formatDay(day, "EEEE")
    else -> formatDay(day, "EEE d MMM")
}

/** Wall clock in ms, ticking on each [periodMs] boundary (minute: status; second: countdowns). */
@Composable
fun rememberNow(periodMs: Long = 60_000): State<Long> = produceState(System.currentTimeMillis()) {
    while (true) {
        delay(periodMs - System.currentTimeMillis() % periodMs)
        value = System.currentTimeMillis()
    }
}
