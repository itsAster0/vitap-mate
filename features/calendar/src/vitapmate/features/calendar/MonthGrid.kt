package vitapmate.features.calendar

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import vitapmate.core.CalendarDay
import vitapmate.core.CalendarMark
import vitapmate.core.CalendarMonth
import vitapmate.ui.MonthDay
import vitapmate.ui.MonthGrid
import vitapmate.ui.monthWeeks

fun weeksIn(month: CalendarMonth): Int = monthWeeks(month.days.first().day, month.days.size)

@Composable
fun MonthGrid(month: CalendarMonth, today: Int, selected: Int?, onDay: (CalendarDay) -> Unit, modifier: Modifier = Modifier) {
    MonthGrid(
        month.days.map { day ->
            val mark = day.mark?.takeUnless { it == CalendarMark.CLASSES }
            MonthDay(day.day, mark?.let { markTone(it) }, mark?.let(::hollow) == true, day.title, band = mark)
        },
        today,
        selected,
        { picked -> month.days.firstOrNull { it.day == picked }?.let(onDay) },
        "calendar",
        modifier,
    )
}
