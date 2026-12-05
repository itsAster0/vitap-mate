package vitapmate.features.grades

import com.composables.icons.lucide.GraduationCap
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Feature

val gradesFeature = Feature("grades", "Grades", Lucide.GraduationCap, pdf = ::gradesPdf) { GradesScreen() }
