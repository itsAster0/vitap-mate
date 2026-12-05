package vitapmate.features.timetable

import com.composables.icons.lucide.CalendarDays
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Feature

val timetableFeature = Feature(
    id = "timetable",
    label = "Timetable",
    icon = Lucide.CalendarDays,
    actions = { TimetableViewToggleButton() },
    pdf = ::timetablePdf,
) { TimetableScreen() }
