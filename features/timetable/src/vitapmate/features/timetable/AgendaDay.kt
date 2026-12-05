package vitapmate.features.timetable

import vitapmate.core.AttendanceCourse
import vitapmate.core.CalendarMark
import vitapmate.core.ClassDay
import vitapmate.core.ClassSlot
import vitapmate.core.DayClass
import vitapmate.core.TimetableDay

/** VIT leaves 10 minutes between classes; only longer gaps are free time. */
const val MIN_BREAK = 20

enum class ClassState { Done, Now, Next, Later }

fun meeting(day: TimetableDay): List<DayClass> = day.classes.filter { it.state != ClassDay.OFF }

/**
 * The attendance course for a class (same code, lab matched to lab); null when attendance has
 * no such course or VTOP has not counted a class yet, so no "0%" shows for a new course.
 */
fun List<AttendanceCourse>.forSlot(slot: ClassSlot): AttendanceCourse? =
    firstOrNull { it.code == slot.code && it.kind == slot.kind && it.total > 0 }

fun classTag(slot: ClassSlot) = "timetable.class.${slot.day}.${slot.start}"

class DayOff(val mark: CalendarMark, val title: String)

class AgendaDay(val day: TimetableDay, today: Int, val minuteNow: Int) {
    val schedule = day.classes
    val slots = meeting(day)
    val labFats = slots.filter { it.state == ClassDay.LAB_FAT }.toSet()
    val isToday = day.day == today
    val past = day.day < today
    val current = if (isToday) slots.firstOrNull { it.slot.start <= minuteNow && it.slot.end > minuteNow } else null
    val next = if (past) null else slots.firstOrNull { !isToday || it.slot.start > minuteNow }
    val remaining = if (isToday) slots.count { it.slot.end > minuteNow } else if (past) 0 else slots.size

    val beforeFirst = isToday && slots.isNotEmpty() && minuteNow < slots.first().slot.start

    val done = slots.isNotEmpty() && current == null && next == null

    /** Classes whose times overlap another class that day (VTOP allows a clash in rare cases). */
    val clashes: Set<DayClass> = slots.filterIndexed { i, a ->
        slots.withIndex().any { (j, b) -> i != j && a.slot.start < b.slot.end && b.slot.start < a.slot.end }
    }.toSet()

    // A class day where only labs are off (after the Lab FAT) is no day off.
    val dayOff = day.mark?.takeIf { slots.isEmpty() && schedule.isNotEmpty() && !day.holdsTheory }?.let { DayOff(it, day.title.orEmpty()) }

    val freeReason: DayOff? = dayOff ?: day.mark?.takeIf {
        slots.isEmpty() && it != CalendarMark.CLASSES && it != CalendarMark.SPECIAL && it != CalendarMark.LAB_FAT
    }?.let { DayOff(it, day.title.orEmpty()) }

    // Plain "Holiday" Sundays and "No instructional day" Mondays say nothing new, so only named
    // days get a note. Lab FAT only when you write one.
    val note: String? = when {
        slots.isNotEmpty() && day.lastClassDay -> "Last class day"
        dayOff != null -> dayOff.title
        day.mark == null || day.mark == CalendarMark.CLASSES ||
            (day.mark == CalendarMark.LAB_FAT && labFats.isEmpty()) ||
            !day.named -> null
        else -> day.title
    }

    val noteIsLabFat: Boolean = day.isLabFat && note != null && note == day.title

    private val gaps = schedule.zipWithNext { a, b -> b.slot.start - a.slot.end }

    fun gapBefore(i: Int): Int = if (i == 0) 0 else gaps[i - 1]

    fun isLastClass(c: DayClass) = c.state == ClassDay.HELD && c.lastClass

    fun stateOf(c: DayClass): ClassState {
        val live = isToday && c.state != ClassDay.OFF
        return when {
            c == current -> ClassState.Now
            c == next && live -> ClassState.Next
            past || (live && c.slot.end <= minuteNow) -> ClassState.Done
            else -> ClassState.Later
        }
    }
}
