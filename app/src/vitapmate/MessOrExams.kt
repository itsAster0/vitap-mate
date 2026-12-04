package vitapmate

import androidx.compose.runtime.*
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Utensils
import vitapmate.domain.NowTab
import vitapmate.data.clockMs
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.features.docs.MessMenu
import vitapmate.features.docs.messFeature
import vitapmate.features.exams.examsFeature
import vitapmate.observability.Log
import vitapmate.ui.Feature

/**
 * One tab, as Rust's `now_tab` picks it: Exams around a paper of today's (in the saved schedule),
 * meal or not; else the mess menu, all of the day's meals, named at meal times for the one on
 * (with a menu set). Its label and icon follow. [refresh] asks again (the shell calls it on start, each time the app
 * comes back and each minute while shown).
 */
object MessOrExams {
    const val ID = "mess_or_exams"

    private var tab by mutableStateOf<NowTab>(NowTab.Menu)

    val feature: Feature
        get() = when (val t = tab) {
            NowTab.Exams -> Feature(ID, examsFeature.label, examsFeature.icon, examsFeature.actions) { examsFeature.content() }
            is NowTab.Meal -> Feature(ID, t.meal.label(), Lucide.Utensils, messFeature.actions) { MessMenu() }
            NowTab.Menu -> Feature(ID, messFeature.label, messFeature.icon, messFeature.actions) { MessMenu() }
        }

    suspend fun refresh() {
        val next = orNull { coreFlow("tab.mess_or_exams") { c, f -> c.nowTab(f, clockMs()) } } ?: return
        if (next != tab) Log.info("ui.shell", "mess or exams: ${next::class.simpleName}")
        tab = next
    }
}
