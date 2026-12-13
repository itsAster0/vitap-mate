package vitapmate.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.snapshots.Snapshot
import vitapmate.core.Route as VtopRoute
import vitapmate.core.SettingsPage

const val MORE = "more"
const val SETTINGS = "settings"
const val INSIGHTS_SETTING = "settings.insights"
const val INSPECTOR = "inspector"
const val ACCOUNT = "account"
const val CONNECTED_APPS = "connected_apps"
const val CONNECTION = "connection"
const val VITIAN_BACKUP = "vitian_backup"
const val DEVELOPER = "developer"
const val ACTIVITY = "activity"
const val ACTIVITY_HISTORY = "activity.history"
const val SYNC_HISTORY = "sync_history"
const val UPDATES = "updates"
const val INBOX = "inbox"
const val FEEDBACK = "feedback"
const val COMMUNITY = "community"

fun VtopRoute.title(): String = when (this) {
    VtopRoute.DIRECT -> "Direct"
    VtopRoute.PROXY -> "Data saver"
}

sealed interface Route {
    val key: String
    val logKey: String get() = key

    data class Screen(val id: String) : Route {
        override val key get() = id
    }

    data class Settings(val page: SettingsPage) : Route {
        override val key get() = "settings.page:${page.name}"
    }

    data object Tabs : Route {
        override val key get() = "settings.tabs"
    }

    data object ThemeStudio : Route {
        override val key get() = "settings.theme_studio"
    }

    data class FlowLog(val flow: String) : Route {
        override val key get() = "flow:$flow"
    }

    data class Detail(val feature: String, val item: String, val title: String) : Route {
        override val key get() = "detail:" + listOf(feature, item, title).joinToString("\u0000")
    }

    data class CommunityDraft(val code: String) : Route {
        override val key get() = "community.draft:$code"
        override val logKey get() = "community.draft"
        override fun toString() = "CommunityDraft(REDACTED)"
    }

    companion object {
        fun parse(key: String): Route = when {
            key == Tabs.key -> Tabs
            key == ThemeStudio.key -> ThemeStudio
            key.startsWith("settings.page:") ->
                SettingsPage.entries.firstOrNull { it.name == key.removePrefix("settings.page:") }?.let(::Settings) ?: Screen(key)
            key.startsWith("flow:") -> FlowLog(key.removePrefix("flow:"))
            key.startsWith("detail:") -> key.removePrefix("detail:").split("\u0000").let { Detail(it[0], it.getOrElse(1) { "" }, it.getOrElse(2) { "" }) }
            key.startsWith("community.draft:") -> CommunityDraft(key.removePrefix("community.draft:"))
            else -> Screen(key)
        }
    }
}

@Stable
class Nav(keys: List<String>) {
    val stack = mutableStateListOf<Route>().apply { addAll(keys.map(Route::parse)) }

    val top: Route get() = stack.last()
    val root: Route get() = stack.first()

    fun tabIn(tabs: List<String>): String? = (root as? Route.Screen)?.id?.takeIf { it in tabs }

    fun goTab(id: String) = Snapshot.withMutableSnapshot {
        stack.clear()
        stack.add(Route.Screen(id))
    }

    fun push(route: Route) {
        if (top != route) stack.add(route)
    }

    fun pop() {
        if (stack.size > 1) stack.removeAt(stack.lastIndex)
    }

    companion object {
        val saver = listSaver<Nav, String>({ nav -> nav.stack.map { it.key } }, ::Nav)
    }
}

val LocalNav = staticCompositionLocalOf<Nav> { error("no Nav") }

/**
 * The route of the entry being drawn. Screens ask it, not the stack, whether they are the root:
 * during back the page below is drawn while the stack still holds the one leaving.
 */
val LocalRoute = staticCompositionLocalOf<Route?> { null }

val LocalUser = staticCompositionLocalOf<String?> { null }

fun interface PageHost {
    @Composable
    fun Draw(
        title: String,
        tag: String,
        actions: @Composable RowScope.() -> Unit,
        content: @Composable (PaddingValues) -> Unit,
    )
}

val LocalPage = staticCompositionLocalOf<PageHost> { error("no PageHost") }

@Composable
fun Page(
    title: String,
    tag: String,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) = LocalPage.current.Draw(title, tag, actions, content)
