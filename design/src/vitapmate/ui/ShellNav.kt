package vitapmate.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.snapshots.Snapshot
import vitapmate.core.Route as VtopRoute
import vitapmate.core.SettingsPage

/** Built-in screen route ids shared between the shell and extracted feature modules. */
const val MORE = "more"
const val SETTINGS = "settings"
/** Settings scrolled to the insights toggle (a screen's hint while insights are off). */
const val INSIGHTS_SETTING = "settings.insights"
const val INSPECTOR = "inspector"
const val ACCOUNT = "account"
const val CONNECTED_APPS = "connected_apps"
const val CONNECTION = "connection"
const val DEVELOPER = "developer"
const val ACTIVITY = "activity"
const val ACTIVITY_HISTORY = "activity.history"
const val SYNC_HISTORY = "sync_history"
const val UPDATES = "updates"
const val INBOX = "inbox"

/** User-facing title for each VTOP route (shared by Connection and Settings). */
fun VtopRoute.title(): String = when (this) {
    VtopRoute.DIRECT -> "Direct"
    VtopRoute.PROXY -> "Data saver"
    VtopRoute.SERVER -> "Sign in for me"
    VtopRoute.UDP -> "Weak network"
}

/** A place in the app: a feature or built-in screen by id, the tab editor, or one flow's log lines. */
sealed interface Route {
    val key: String

    data class Screen(val id: String) : Route {
        override val key get() = id
    }

    /** One of Rust's settings pages, opened from a Settings hub row. */
    data class Settings(val page: SettingsPage) : Route {
        override val key get() = "settings.page:${page.name}"
    }

    data object Tabs : Route {
        override val key get() = "settings.tabs"
    }

    data class FlowLog(val flow: String) : Route {
        override val key get() = "flow:$flow"
    }

    /** A feature's detail screen ([Feature.detail]) for [item], titled [title]. */
    data class Detail(val feature: String, val item: String, val title: String) : Route {
        override val key get() = "detail:" + listOf(feature, item, title).joinToString("\u0000")
    }

    companion object {
        fun parse(key: String): Route = when {
            key == Tabs.key -> Tabs
            key.startsWith("settings.page:") ->
                SettingsPage.entries.firstOrNull { it.name == key.removePrefix("settings.page:") }?.let(::Settings) ?: Screen(key)
            key.startsWith("flow:") -> FlowLog(key.removePrefix("flow:"))
            key.startsWith("detail:") -> key.removePrefix("detail:").split("\u0000").let { Detail(it[0], it.getOrElse(1) { "" }, it.getOrElse(2) { "" }) }
            else -> Screen(key)
        }
    }
}

/**
 * The back stack. Its root is a bar tab; everything opened from there is pushed on top. Survives
 * process death as route keys.
 */
@Stable
class Nav(keys: List<String>) {
    val stack = mutableStateListOf<Route>().apply { addAll(keys.map(Route::parse)) }

    val top: Route get() = stack.last()
    val root: Route get() = stack.first()

    /** The tab shown as selected: the root, when it is in [tabs]. */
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

/** The signed-in username, for the avatar and Account; null while unknown. */
val LocalUser = staticCompositionLocalOf<String?> { null }

/**
 * The shell's page chrome, provided by `app`: draws the tab bar (when a tab root) or the
 * back-arrow top bar, and passes content padding that clears both bars.
 */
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

/** One screen in the shell, drawn via [LocalPage]. */
@Composable
fun Page(
    title: String,
    tag: String,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) = LocalPage.current.Draw(title, tag, actions, content)
