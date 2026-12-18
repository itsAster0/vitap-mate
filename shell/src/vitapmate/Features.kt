package vitapmate

import com.composables.icons.lucide.Bell
import com.composables.icons.lucide.LayoutGrid
import vitapmate.data.AppStore
import vitapmate.data.demo
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Settings
import com.composables.icons.lucide.Shapes
import com.composables.icons.lucide.SquareActivity
import com.composables.icons.lucide.Utensils
import com.composables.icons.lucide.UserCheck
import vitapmate.features.biometric.biometricFeature
import vitapmate.features.calendar.calendarFeature
import vitapmate.features.coursepage.coursePageFeature
import vitapmate.features.docs.docsFeature
import vitapmate.features.docs.messFeature
import vitapmate.features.exams.examsFeature
import vitapmate.features.faculty.facultyFeature
import vitapmate.features.grades.gradesFeature
import vitapmate.features.marks.marksFeature
import vitapmate.features.outing.outingFeature
import vitapmate.features.profile.profileFeature
import com.composables.icons.lucide.CalendarDays
import vitapmate.features.vtop.vtopFeature
import vitapmate.features.wrapped.wrappedFeature
import vitapmate.ui.COMMUNITY
import vitapmate.ui.Feature
import vitapmate.ui.INBOX
import vitapmate.ui.INSPECTOR
import vitapmate.ui.MORE
import vitapmate.ui.SETTINGS

val featureGroups: List<Pair<String, List<Feature>>> = listOf(
    "Academics" to listOf(
        Feature("timetable", "Timetable", Lucide.CalendarDays, pdf = ::timetablePdf) { ScriptScreen("timetable") },
        Feature("attendance", "Attendance", Lucide.UserCheck, detail = { item -> ScriptScreen("attendance", item) }) {
            ScriptScreen("attendance")
        },
        coursePageFeature,
        examsFeature,
        marksFeature,
        gradesFeature,
        calendarFeature,
        facultyFeature,
    ),
    "Campus" to listOf(outingFeature, biometricFeature, messFeature),
    "Tools" to listOf(docsFeature, profileFeature, vtopFeature),
)

/**
 * Every feature, in the order More and Settings list them. The one place a feature is listed:
 * its id is its route, its settings key and its log src (`ui.<id>`). Wrapped is opened only by
 * its route (More's card), so it is in no group.
 */
val features: List<Feature> = featureGroups.flatMap { it.second } + wrappedFeature

val builtIns: List<Feature> = listOf(
    Feature(MORE, "More", Lucide.LayoutGrid) {},
    Feature(SETTINGS, "Settings", Lucide.Settings) {},
    Feature(INSPECTOR, "Inspector", Lucide.SquareActivity) {},
)

/** App-level screens that can be pinned to the bottom bar without duplicating More's App group. */
val extraTabFeatures: List<Feature> = listOf(
    Feature(COMMUNITY, "Community", Lucide.Shapes) {},
    Feature(INBOX, "Changes", Lucide.Bell) {},
)

val tabChoices: List<Feature> = features.filterNot { it.fullScreen } +
    Feature(MessOrExams.ID, "Mess or exams", Lucide.Utensils) {} +
    extraTabFeatures +
    builtIns.filter { it.id != INSPECTOR }

/** Need a real VTOP session or the server: hidden for the demo account ([AppStore.view.account.demo]). */
val notInDemo = setOf(vtopFeature.id)

fun available(f: Feature): Boolean = when {
    f.id == COMMUNITY -> AppStore.view.features.serverConfigured
    AppStore.view.account.demo && f.id in notInDemo -> false
    else -> true
}

fun featureById(id: String): Feature? = if (id == MessOrExams.ID) MessOrExams.feature else (features + extraTabFeatures + builtIns).firstOrNull { it.id == id }
