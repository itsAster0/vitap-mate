package vitapmate

import androidx.compose.runtime.Composable
import androidx.compose.runtime.saveable.rememberSaveable
import vitapmate.core.defaultSettings
import vitapmate.data.Settings
import vitapmate.ui.Nav

/** Bar tabs: the saved ids that still exist (core keeps at most 5 and always More). */
val navTabs: List<String>
    get() = Settings.current.navTabs.filter { id -> tabChoices.any { it.id == id && available(it) } }.ifEmpty { defaultSettings().navTabs }

/** The tab shown as selected: the root, when it is in [navTabs]. */
val Nav.tab: String? get() = tabIn(navTabs)

@Composable
fun rememberNav(): Nav = rememberSaveable(saver = Nav.saver) { Nav(listOf(navTabs.first())) }
