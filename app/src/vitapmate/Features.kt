package vitapmate

import com.composables.icons.lucide.LayoutGrid
import vitapmate.data.AppStore
import vitapmate.data.demo
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Settings
import com.composables.icons.lucide.SquareActivity
import com.composables.icons.lucide.Utensils
import vitapmate.features.attendance.attendanceFeature
import vitapmate.features.biometric.biometricFeature
import vitapmate.features.calendar.calendarFeature
import vitapmate.features.coursepage.coursePageFeature
import vitapmate.features.docs.docsFeature
import vitapmate.features.docs.messFeature
import vitapmate.features.exams.examsFeature
import vitapmate.features.grades.gradesFeature
import vitapmate.features.marks.marksFeature
import vitapmate.features.outing.outingFeature
import vitapmate.features.profile.profileFeature
import vitapmate.features.timetable.timetableFeature
import vitapmate.features.vtop.vtopFeature
import vitapmate.features.wrapped.wrappedFeature
import vitapmate.ui.Feature

/** More's sections, three features to a row. */
val featureGroups: List<Pair<String, List<Feature>>> = listOf(
    "Classes" to listOf(timetableFeature, attendanceFeature, coursePageFeature),
    "Exams and results" to listOf(examsFeature, marksFeature, gradesFeature),
    "Campus" to listOf(calendarFeature, outingFeature, biometricFeature, messFeature),
    "Tools" to listOf(docsFeature, profileFeature, vtopFeature),
)

/**
 * Every feature, in the order More and Settings list them. The one place a feature is listed:
 * its id is its route, its settings key and its log src (`ui.<id>`). Wrapped is opened only by
 * its route (More's card), so it is in no group.
 */
val features: List<Feature> = featureGroups.flatMap { it.second } + wrappedFeature

/** Screens the shell itself provides; they can be tabs too. Their content is drawn by [Shell]. */
const val MORE = "more"
const val SETTINGS = "settings"
/** Settings scrolled to the insights toggle (a screen's hint while insights are off). */
const val INSIGHTS_SETTING = "settings.insights"
const val INSPECTOR = "inspector"

val builtIns: List<Feature> = listOf(
    Feature(MORE, "More", Lucide.LayoutGrid) {},
    Feature(SETTINGS, "Settings", Lucide.Settings) {},
    Feature(INSPECTOR, "Inspector", Lucide.SquareActivity) {},
)

/** What can be a tab: features first, then [MessOrExams] (named for both in the tab picker), then the built-ins. */
val tabChoices: List<Feature> = features.filterNot { it.fullScreen } +
    Feature(MessOrExams.ID, "Mess or exams", Lucide.Utensils) {} + builtIns.filter { it.id != INSPECTOR }

/** Need a real VTOP session or the server: hidden for the demo account ([AppStore.view.account.demo]). */
val notInDemo = setOf(vtopFeature.id)

/** Whether [f] is offered to this account. */
fun available(f: Feature): Boolean = !(AppStore.view.account.demo && f.id in notInDemo)

fun featureById(id: String): Feature? = if (id == MessOrExams.ID) MessOrExams.feature else (features + builtIns).firstOrNull { it.id == id }
