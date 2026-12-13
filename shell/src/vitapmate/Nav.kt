package vitapmate

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import vitapmate.data.AppStore
import vitapmate.data.Settings
import vitapmate.data.demo
import vitapmate.ui.Nav

private val defaultNavTabs = listOf("timetable", "attendance", "mess_or_exams", "more")

val navTabs: List<String>
    get() = Settings.current.navTabs.filter { id -> tabChoices.any { it.id == id && available(it) } }.ifEmpty { defaultNavTabs }

@Composable
fun rememberNavTabs(): List<String> {
    val configured = Settings.current.navTabs
    val demo = AppStore.view.account.demo
    val serverConfigured = AppStore.view.features.serverConfigured
    return remember(configured, demo, serverConfigured) {
        configured.filter { id -> tabChoices.any { it.id == id && available(it) } }.ifEmpty { defaultNavTabs }
    }
}

val Nav.tab: String? get() = tabIn(navTabs)

@Composable
fun rememberNav(): Nav = rememberSaveable(saver = Nav.saver) { Nav(listOf(navTabs.first())) }
