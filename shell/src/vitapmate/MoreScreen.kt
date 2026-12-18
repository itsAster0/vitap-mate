package vitapmate

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MessageSquare
import com.composables.icons.lucide.Unplug
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.core.ScreenGroup
import vitapmate.core.ScreenMeta
import vitapmate.core.SettingChange
import vitapmate.core.navTabsAdd
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.Settings
import vitapmate.data.demo
import vitapmate.data.orNull
import vitapmate.features.community.CommunityMoreCard
import vitapmate.observability.Log
import vitapmate.platform.nowMs
import vitapmate.ui.AppTheme
import vitapmate.ui.COMMUNITY
import vitapmate.ui.CONNECTED_APPS
import vitapmate.ui.Chevron
import vitapmate.ui.FEEDBACK
import vitapmate.ui.Feature
import vitapmate.ui.GroupItem
import vitapmate.ui.ListGroup
import vitapmate.ui.LocalNav
import vitapmate.ui.MORE
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.StatusChip
import vitapmate.ui.ThemeBadge
import vitapmate.ui.UPDATES
import vitapmate.ui.rememberFeedbackUnread
import vitapmate.ui.rememberHaptics
import vitapmate.ui.scriptIcon
import vitapmate.ui.showToast
import vitapmate.ui.tappable
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.SurfaceRole

private fun chunkBalanced(items: List<Feature>): List<List<Feature>> = when {
    items.isEmpty() -> emptyList()
    items.size <= 3 -> listOf(items)
    items.size == 4 -> listOf(items.take(2), items.drop(2))
    items.size % 3 == 1 -> items.dropLast(4).chunked(3) + items.takeLast(4).chunked(2)
    else -> items.chunked(3)
}

/** More's sections, by the group a script pack puts its screens in. */
private val SECTION_GROUPS = mapOf("Academics" to ScreenGroup.ACADEMICS, "Campus" to ScreenGroup.CAMPUS, "Tools" to ScreenGroup.TOOLS)

/**
 * The script pack's screens no tile of the app opens yet, as tiles of their own by group: none for
 * one item, none hidden. They follow the pack, so they change when another is installed.
 */
@Composable
private fun rememberScriptTiles(): Map<ScreenGroup, List<Feature>> {
    val pack = rememberScriptPack()
    val screens by produceState(emptyList<ScreenMeta>(), pack) {
        value = orNull { withContext(Dispatchers.IO) { AppCore.await().listScriptScreens() } }.orEmpty()
    }
    return remember(screens) {
        screens
            .filter { it.group != ScreenGroup.HIDDEN && !it.detail && featureById(it.id) == null }
            .sortedBy { it.order }
            .groupBy({ it.group }) { Feature("$SCRIPT_ROUTE${it.id}", it.title, scriptIcon(it.icon), fullScreen = it.fullScreen) {} }
    }
}

private fun toolLabel(feature: Feature): String = when (feature.id) {
    "profile" -> "My details"
    else -> feature.label
}

private fun toolSubtitle(feature: Feature): String? = when (feature.id) {
    "docs" -> "Saved files, passes and PDFs"
    "profile" -> "Student profile and mentor"
    "vtop" -> "Open the VTOP website"
    else -> null
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun MoreScreen() {
    val nav = LocalNav.current
    val tabs = rememberNavTabs()
    val demo = AppStore.view.account.demo
    val feedbackUnread = rememberFeedbackUnread()
    val haptics = rememberHaptics()
    val scripted = rememberScriptTiles()
    val tileShape = AppTheme.design.surface.containerShape(SurfaceRole.Tile, ListItemDefaults.segmentedShapes(1, 3).shape)
    val sectionShapes = listOf(
        AppTheme.design.surface.badgeShape(BadgeRole.Icon, 0),
        AppTheme.design.surface.badgeShape(BadgeRole.Icon, 1),
        AppTheme.design.surface.badgeShape(BadgeRole.Icon, 2),
        AppTheme.design.surface.badgeShape(BadgeRole.Icon, 3),
    )
    fun pin(feature: Feature) {
        val next = navTabsAdd(tabs, feature.id)
        if (next == tabs) {
            haptics.reject()
            showToast("The bar is full", "Long-press the bar to edit tabs")
            return
        }
        val before = tabs
        haptics.confirm()
        Settings.set(SettingChange.NavTabs(next))
        Log.info("ui.more", "pin ${feature.id}")
        showToast(
            "Pinned ${feature.label}",
            "Long-press the bar to reorder",
            "Undo" to { Settings.set(SettingChange.NavTabs(before)) },
            icon = feature.icon,
        )
    }

    fun scriptedIn(title: String) = SECTION_GROUPS[title]?.let { scripted[it] }.orEmpty()
    val tileGroups = remember(tabs, demo, scripted) {
        featureGroups
            .filterNot { it.first == "Tools" }
            .mapIndexedNotNull { index, (title, group) ->
                val shown = group.filter { available(it) && it.id !in tabs } + scriptedIn(title)
                if (shown.isEmpty()) null else Triple(index, title, chunkBalanced(shown))
            }
    }
    val tools = remember(tabs, demo, scripted) {
        featureGroups
            .firstOrNull { it.first == "Tools" }
            ?.second
            ?.filter { available(it) && it.id !in tabs }
            .orEmpty() + scriptedIn("Tools")
    }

    Page("More", MORE) { padding ->
        LazyColumn(contentPadding = padding) {
            item("wrapped") { WrappedCard() }
            tileGroups.forEach { (index, title, rows) ->
                item(title) {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            title,
                            Modifier.padding(start = 16.dp).semantics { heading() },
                            style = MaterialTheme.typography.titleSmall,
                            color = MaterialTheme.colorScheme.primary,
                        )
                        val shape = sectionShapes.getOrElse(index) { sectionShapes[0] }
                        Column(Modifier.clip(MaterialTheme.shapes.extraLarge), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                            rows.forEach { row ->
                                Row(horizontalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                                    row.forEach { f ->
                                        val onClick: () -> Unit = remember(f.id, nav) { { nav.push(Route.Screen(f.id)) } }
                                        // A script's screen is no tab: the bar knows only the app's own.
                                        val onLongClick: (() -> Unit)? = if (f.fullScreen || f.id.startsWith(SCRIPT_ROUTE)) null else ({ pin(f) })
                                        FeatureTile(f, shape, tileShape, onClick, onLongClick, Modifier.weight(1f))
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if (tools.isNotEmpty()) {
                item("tools") {
                    ListGroup("Tools") {
                        tools.forEach { f ->
                            GroupItem(
                                toolLabel(f),
                                "more.${f.id}",
                                f.icon,
                                toolSubtitle(f),
                                onClick = { nav.push(Route.Screen(f.id)) },
                                trailing = { Chevron() },
                            )
                        }
                    }
                }
            }
            if (COMMUNITY !in tabs) {
                item("community") {
                    CommunityMoreCard { nav.push(Route.Screen(COMMUNITY)) }
                }
            }
            // The demo account reaches no server; uninvited users see the invite-only screen on open.
            if (!demo && AppStore.view.features.serverConfigured) {
                item("app_extras") {
                    ListGroup(null) {
                        GroupItem(
                            "Connected apps",
                            "more.connected_apps",
                            Lucide.Unplug,
                            "Browser extension and AI apps",
                            onClick = { nav.push(Route.Screen(CONNECTED_APPS)) },
                            trailing = { Chevron() },
                        )
                        GroupItem(
                            "Feedback",
                            "more.feedback",
                            Lucide.MessageSquare,
                            if (feedbackUnread > 0) "You have a new reply" else "Report a bug or suggest an idea",
                            onClick = { nav.push(Route.Screen(FEEDBACK)) },
                            trailing = {
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                                    if (feedbackUnread > 0) StatusChip("$feedbackUnread new", AppTheme.tones.accentTone)
                                    Chevron()
                                }
                            },
                        )
                    }
                }
            }
            item("about") {
                AboutFooter { nav.push(Route.Screen(UPDATES)) }
            }
        }
    }
}

@Composable
private fun AboutFooter(onClick: () -> Unit) {
    val host = LocalHostAppActions.current
    val version = host.appVersionName.takeIf { it.isNotBlank() && it != "unspecified" }
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val muted = scheme.onSurfaceVariant
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 24.dp, vertical = 12.dp)
            .clip(MaterialTheme.shapes.large)
            .tappable(onClick, "About Vitap Mate", Role.Button)
            .padding(vertical = 12.dp, horizontal = 16.dp)
            .testTag("more.about"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(
                Modifier.size(22.dp).background(tones.accentTone.subtle, AppTheme.shapes.small),
                Alignment.Center,
            ) {
                host.AppBrandIcon(Modifier.size(13.dp), tint = tones.accentTone.base)
            }
            Text(
                version?.let { "Vitap Mate · v$it" } ?: "Vitap Mate",
                style = MaterialTheme.typography.labelLarge,
                color = muted,
            )
        }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                "About, what's new & credits",
                style = MaterialTheme.typography.bodySmall,
                color = muted.copy(alpha = 0.78f),
            )
            Icon(
                Lucide.ChevronRight,
                null,
                Modifier.size(14.dp),
                tint = muted.copy(alpha = 0.78f),
            )
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FeatureTile(
    feature: Feature,
    shape: Shape,
    tileShape: Shape,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val design = AppTheme.design
    val resolvedIcon = design.controls.iconOverride(feature.id) ?: feature.icon
    design.surface.Container(
        role = SurfaceRole.Tile,
        modifier = modifier
            .clip(tileShape)
            .combinedClickable(
                onClickLabel = feature.label,
                onLongClickLabel = if (onLongClick != null) "Pin ${feature.label} to the bar" else null,
                onLongClick = onLongClick,
                role = Role.Button,
                onClick = onClick,
            )
            .testTag("more.${feature.id}"),
        shape = tileShape,
        fill = AppTheme.colors.card,
        borderColor = null,
        onClick = null,
        padding = PaddingValues(0.dp),
    ) {
        Column(
            Modifier.fillMaxWidth().padding(start = 4.dp, top = 18.dp, end = 4.dp, bottom = 14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            if (design.surface.id == vitapmate.ui.system.EXPRESSIVE_ID) {
                Box(Modifier.size(54.dp).background(scheme.secondaryContainer, shape), Alignment.Center) {
                    Icon(resolvedIcon, null, Modifier.size(24.dp), tint = scheme.onSecondaryContainer)
                }
            } else {
                ThemeBadge(BadgeRole.Icon, scheme.secondaryContainer, Modifier.size(54.dp)) {
                    design.controls.ThemedIcon(
                        icon = resolvedIcon,
                        contentDescription = null,
                        modifier = Modifier.size(24.dp),
                        tint = scheme.onSecondaryContainer,
                    )
                }
            }
            Text(
                feature.label,
                Modifier.fillMaxWidth().padding(top = 10.dp),
                style = MaterialTheme.typography.labelLarge,
                color = scheme.onSurface,
                textAlign = TextAlign.Center,
                maxLines = 1,
            )
        }
    }
}

@Composable
fun sectionShape(index: Int): Shape = AppTheme.design.surface.badgeShape(BadgeRole.Icon, index)

@Composable
fun rememberAppVersion(): String? {
    val host = LocalHostAppActions.current
    val name = host.appVersionName.takeIf { it.isNotBlank() && it != "unspecified" } ?: return null
    val code = host.appVersionCode
    return if (code in 1L until Long.MAX_VALUE) "$name ($code)" else name
}

@Composable
fun rememberDeveloperTaps(): () -> Unit {
    val haptics = rememberHaptics()
    val taps = remember { longArrayOf(0, 0) } // count, last tap ms
    return {
        val now = nowMs()
        taps[0] = if (now - taps[1] > 1_500) 1 else taps[0] + 1
        taps[1] = now
        val left = 7 - taps[0]
        when {
            left == 0L -> {
                taps[0] = 0
                haptics.confirm()
                if (Settings.current.developerEnabled) {
                    showToast("Developer options are already on", "")
                } else {
                    Settings.set(SettingChange.DeveloperEnabled(true))
                    Log.info("ui.settings", "developer on")
                    showToast("Developer options enabled", "Find them under Diagnostics in Settings.")
                }
            }
            // No countdown toast: it would sit over the row being tapped.
            else -> haptics.tick()
        }
    }
}
