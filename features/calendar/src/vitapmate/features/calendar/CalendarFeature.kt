package vitapmate.features.calendar

import com.composables.icons.lucide.CalendarDays
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Feature

val calendarFeature = Feature("calendar", "Calendar", Lucide.CalendarDays) { CalendarScreen() }
