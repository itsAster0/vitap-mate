package vitapmate.ui

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlin.test.Test
import kotlin.test.assertEquals
import vitapmate.data.DAY_MS

class TimeFormatTest {
    @Test
    fun nextTickMsAdvancesToNextExactBoundary() {
        assertEquals(60_000L, nextTickMs(0L, 60_000L))
        assertEquals(60_000L, nextTickMs(59_999L, 60_000L))
        assertEquals(120_000L, nextTickMs(60_000L, 60_000L))
        assertEquals(2_000L, nextTickMs(1_000L, 1_000L))
        assertEquals(2_000L, nextTickMs(1_500L, 1_000L))
    }

    @Test
    fun formatDayMatchesSimpleDateFormatAcrossPatternsAndLeapYears() {
        val utc = TimeZone.getTimeZone("UTC")
        val patterns = listOf(
            "d", "M", "MM", "MMM", "MMMM", "y", "yy", "yyyy",
            "EEE", "EEEE", "EEE d", "d MMM", "d MMMM", "EEE d MMM",
            "EEEE d MMM", "EEEE d MMMM", "EEEE, d MMMM", "EEE, d MMM",
            "d MMM yyyy", "d MMM y", "MMMM yyyy", "yyyy-MM-dd",
        )
        // Covers pre-1970, leap days (2000, 2024, 2028), non-leap century (1900, 2100), and recent dates.
        val sampleDays = listOf(-366, -1, 0, 1, 10957, 11016, 19782, 19783, 20088, 20500, 21242, 47541)
        for (pattern in patterns) {
            val ref = SimpleDateFormat(pattern, Locale.US).apply { timeZone = utc }
            for (day in sampleDays) {
                val expected = ref.format(Date(day * DAY_MS))
                assertEquals(expected, formatDay(day, pattern), "day=$day pattern=$pattern")
            }
        }
        assertEquals(29, dayOfMonth(19782))
        assertEquals("January", monthName(1))
        assertEquals("December", monthName(12))
    }

    @Test
    fun clockAndDurationFormattingMatchExpected() {
        assertEquals("00:05", clock(5, h24 = true))
        assertEquals("12:05 AM", clock(5, h24 = false))
        assertEquals("12:00 PM", clock(12 * 60, h24 = false))
        assertEquals("1:07 PM", clock(13 * 60 + 7, h24 = false))
        assertEquals("23:59", clock(23 * 60 + 59, h24 = true))
        assertEquals("11:59 PM", clock(23 * 60 + 59, h24 = false))

        assertEquals("0 ms", durationText(-5))
        assertEquals("46 ms", durationText(46))
        assertEquals("1.0 s", durationText(1_000))
        assertEquals("8.4 s", durationText(8_400))
        assertEquals("8.5 s", durationText(8_450))
        assertEquals("27 s", durationText(27_000))
        assertEquals("2m 5s", durationText(125_000))
    }

    @Test
    fun relativeTimeMatchesCalendarBoundaries() {
        val tz = TimeZone.getDefault()
        val now = 1_750_000_000_000L
        assertEquals("just now", relativeTime(now - 10_000L, now))
        assertEquals("5 h ago", relativeTime(now - 5 * 3_600_000L, now))

        val sameDayEarly = now - 13 * 3_600_000L
        val fmtTime = SimpleDateFormat("h:mm a", Locale.US).apply { timeZone = tz }
        val fmtShort = SimpleDateFormat("d MMM", Locale.US).apply { timeZone = tz }
        val fmtYear = SimpleDateFormat("d MMM y", Locale.US).apply { timeZone = tz }

        // 15 hours earlier might be today or yesterday depending on local timezone; verify against SimpleDateFormat.
        val nowLocalDay = (now + tz.getOffset(now)).floorDiv(DAY_MS)
        val earlyLocalDay = (sameDayEarly + tz.getOffset(sameDayEarly)).floorDiv(DAY_MS)
        val expectedPrefix = if (nowLocalDay == earlyLocalDay) "today " else "yesterday "
        assertEquals(expectedPrefix + fmtTime.format(Date(sameDayEarly)), relativeTime(sameDayEarly, now))

        val tenDaysAgo = now - 10 * DAY_MS
        assertEquals(fmtShort.format(Date(tenDaysAgo)), relativeTime(tenDaysAgo, now))

        val lastYear = now - 400 * DAY_MS
        assertEquals(fmtYear.format(Date(lastYear)), relativeTime(lastYear, now))
    }
}
