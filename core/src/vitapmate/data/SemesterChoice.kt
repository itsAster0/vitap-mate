package vitapmate.data

import androidx.compose.runtime.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.PageActivity
import vitapmate.core.SemesterState
import vitapmate.core.ServerAction
import vitapmate.core.Semesters
import vitapmate.observability.Log
import vitapmate.observability.flow

/**
 * VTOP's semesters and the one pages show, from Rust's shell ([AppStore]; Rust keeps the pick and
 * a cache per semester). Pages are keyed on [selected], so picking another semester reloads every
 * open page. While [selected] is null the app shows the semester picker.
 */
object SemesterChoice {
    val state: SemesterState get() = AppStore.view.semesters

    val semesters: Semesters? get() = (state as? SemesterState.Ready)?.semesters

    val selected: String? get() = semesters?.selected

    val loading: Boolean
        get() = state.let { it is SemesterState.Loading || (it as? SemesterState.Ready)?.activity is PageActivity.Refreshing }

    val problem: Problem?
        get() = when (val s = state) {
            is SemesterState.Failed -> s.problem
            is SemesterState.Ready -> (s.activity as? PageActivity.Stale)?.problem
            SemesterState.None, SemesterState.Loading -> null
        }

    /**
     * The cached list and pick (a page fetch caches the list too), without the network; returned
     * too, since [state] shows it only once Rust's push lands.
     */
    suspend fun readCache(flow: String): Semesters? =
        (offMain("ui.semesters", "read cache", flow) { AppCore.await().semesterReadCache(flow) } as? SemesterState.Ready)?.semesters

    suspend fun refresh(trigger: String) = flow("semesters.refresh") { f ->
        offMain("ui.semesters", "refresh", f) { AppCore.await().semesterRefresh(f, trigger) }
    }

    fun pick(id: String) {
        AppScope.launch {
            flow("semesters.select") { f ->
                if (withContext(Dispatchers.IO) { AppCore.await().semesterPick(f, id) }) sendToServer()
            }
        }
    }

    private fun sendToServer() {
        AppScope.launch {
            flow("semesters.server") { f ->
                attempt { withContext(Dispatchers.IO) { AppCore.await().serverAction(f, ServerAction.SendSemester) } }
                    .onFailure { Log.info("ui.semesters", "not sent to the server: ${it::class.simpleName}", f) }
            }
        }
    }
}
