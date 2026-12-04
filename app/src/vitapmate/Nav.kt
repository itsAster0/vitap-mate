package vitapmate

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import vitapmate.data.AppStore
import vitapmate.data.Settings
import vitapmate.data.demo
import vitapmate.ui.Nav

private val defaultNavTabs = listOf("timetable", "attendance", "more")

/** Bar tabs: the saved ids that still exist (core keeps at most 5 and always More). */
val navTabs: List<String>
    get() = Settings.current.navTabs.filter { id -> tabChoices.any { it.id == id && available(it) } }.ifEmpty { defaultNavTabs }

/** Memoized bar tabs for Compose screens; recomputes only when settings or demo mode changes. */
@Composable
fun rememberNavTabs(): List<String> {
    val configured = Settings.current.navTabs
    val demo = AppStore.view.account.demo
    return remember(configured, demo) {
        configured.filter { id -> tabChoices.any { it.id == id && available(it) } }.ifEmpty { defaultNavTabs }
    }
}

/** The tab shown as selected: the root, when it is in [navTabs]. */
val Nav.tab: String? get() = tabIn(navTabs)

@Composable
fun rememberNav(): Nav = rememberSaveable(saver = Nav.saver) { Nav(listOf(navTabs.first())) }
