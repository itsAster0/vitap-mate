package vitapmate

import vitapmate.core.ClassKind
import vitapmate.data.AppCore
import vitapmate.data.PdfTable
import vitapmate.data.SemesterChoice
import vitapmate.platform.Platform
import vitapmate.platform.is24HourClock
import vitapmate.ui.clock

private val WEEKDAYS = listOf("Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday")

internal suspend fun timetablePdf(flow: String): String? {
    val tt = AppCore.await().cachedTimetable(flow)?.takeIf { it.slots.isNotEmpty() } ?: return null
    val h24 = is24HourClock()
    return Platform.pdf.write(
        "timetable",
        "Timetable",
        listOfNotNull(SemesterChoice.semesters?.items?.firstOrNull { it.id == tt.semesterId }?.name, "Times are India time (IST)"),
        tt.slots.groupBy { it.day }.entries.sortedBy { it.key }.map { (day, slots) ->
            PdfTable(
                WEEKDAYS.getOrElse(day) { "Day ${day + 1}" },
                listOf("TIME", "COURSE", "CODE", "SLOT", "ROOM", "FACULTY"),
                listOf(2.7f, 3.8f, 1.2f, 1.1f, 1.5f, 2.4f),
                slots.sortedBy { it.start }.map { s ->
                    listOf(
                        "${clock(s.start, h24)} – ${clock(s.end, h24)}",
                        if (s.kind == ClassKind.LAB) "${s.name} (Lab)" else s.name,
                        s.code,
                        s.slot,
                        listOf(s.room, s.block).filter { it.isNotEmpty() }.joinToString(" "),
                        s.faculty,
                    )
                },
            )
        },
    )
}
