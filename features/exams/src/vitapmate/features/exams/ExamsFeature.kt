package vitapmate.features.exams

import com.composables.icons.lucide.CalendarClock
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Feature

val examsFeature = Feature("exams", "Exams", Lucide.CalendarClock) { ExamsScreen() }
