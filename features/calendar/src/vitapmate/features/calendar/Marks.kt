package vitapmate.features.calendar

import androidx.compose.runtime.Composable
import vitapmate.core.CalendarMark
import vitapmate.ui.AppTheme
import vitapmate.ui.Tone
import vitapmate.ui.neutralTone

@Composable
fun markTone(mark: CalendarMark): Tone? {
    val tones = AppTheme.tones
    return when (mark) {
        CalendarMark.EXAM -> tones.danger
        CalendarMark.LAB_FAT -> tones.warning
        CalendarMark.HOLIDAY -> tones.success
        CalendarMark.SPECIAL -> tones.accentTone
        CalendarMark.NO_CLASSES -> neutralTone
        CalendarMark.CLASSES -> null
    }
}

fun markLabel(mark: CalendarMark): String = when (mark) {
    CalendarMark.EXAM -> "Exam"
    CalendarMark.LAB_FAT -> "Lab FAT"
    CalendarMark.HOLIDAY -> "Holiday"
    CalendarMark.SPECIAL -> "Event"
    CalendarMark.NO_CLASSES -> "No classes"
    CalendarMark.CLASSES -> "Classes"
}

fun hollow(mark: CalendarMark) = mark == CalendarMark.NO_CLASSES

fun sundayIndex(day: Int): Int = Math.floorMod(day + 4, 7)
