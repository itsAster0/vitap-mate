package vitapmate.features.account

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Minimize2
import com.composables.icons.lucide.School
import com.composables.icons.lucide.Server
import com.composables.icons.lucide.ShieldCheck
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.TriangleAlert
import java.text.DateFormat
import java.util.Date
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import vitapmate.core.Route as VtopRoute
import vitapmate.core.RouteStatus
import vitapmate.core.SkippedRoute
import vitapmate.core.VitianBackup
import vitapmate.core.VitianStatus
import vitapmate.data.Activity
import vitapmate.data.AppStore
import vitapmate.data.coreFlow
import vitapmate.data.demo
import vitapmate.data.orNull
import vitapmate.observability.logAction
import vitapmate.ui.AppTheme
import vitapmate.ui.CONNECTION
import vitapmate.ui.Chevron
import vitapmate.ui.Dot
import vitapmate.ui.GroupItem
import vitapmate.ui.ListGroup
import vitapmate.ui.LocalNav
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.VITIAN_BACKUP
import vitapmate.ui.ago
import vitapmate.ui.heroCookie
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberNow
import vitapmate.ui.title

/** Last read route status, so Connection renders its hero on frame 1 while refreshing in place. */
private var lastRouteStatus: RouteStatus? = null

private class RouteChoice(val route: VtopRoute, val title: String, val icon: ImageVector, val summary: String)

private val CHOICES = listOf(
    RouteChoice(VtopRoute.DIRECT, "Direct", Lucide.Smartphone, "Connects straight to VTOP from your phone"),
    RouteChoice(VtopRoute.PROXY, "Data saver", Lucide.Minimize2, "Compresses VTOP pages through Vitap Mate — uses about 6× less mobile data"),
)

@Composable
fun ConnectionScreen() {
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    val haptics = rememberHaptics()
    var status by remember { mutableStateOf(lastRouteStatus) }
    val vitian = AppStore.view.vitian
    val isDemo = AppStore.view.account.demo
    suspend fun load() {
        val loaded = orNull { coreFlow("connection.status") { c, f -> c.routeStatus(f) } }
        if (loaded != null) {
            lastRouteStatus = loaded
            status = loaded
        }
    }
    // Read again after each VTOP run (the route it took, one skipped after failing), and when
    // the soonest skip ends. Keyed on the run itself: a long flow can hold more than one.
    val lastRun = Activity.latestFinished
    LaunchedEffect(lastRun) { load() }
    LaunchedEffect(status) {
        delay((status?.retryInSecs ?: return@LaunchedEffect) * 1000)
        load()
    }
    fun choose(route: VtopRoute) {
        haptics.toggle(true)
        scope.logAction("connection.choose", "ui.connection", "route ${route.name.lowercase()}")
        scope.launch {
            orNull { coreFlow("connection.set") { c, f -> c.setRoute(f, route) } }
            load()
        }
    }

    Page("How the app reaches VTOP", CONNECTION) { padding ->
        LazyColumn(contentPadding = padding) {
            status?.let { current -> item(key = "hero") { RouteHero(current, Modifier.animateItem()) } }
            item(key = "choices") {
                ListGroup(
                    "Connection mode",
                    Modifier.animateItem(),
                    footer = "If Data saver fails, the app skips it for 5 minutes and goes straight to VTOP, so you still get your data.",
                ) {
                    CHOICES.forEach { choice ->
                        val selected = status?.chosen == choice.route
                        val skip = status?.skipped?.firstOrNull { it.route == choice.route }
                        GroupItem(
                            choice.title,
                            "connection.${choice.route.name.lowercase()}",
                            choice.icon,
                            choice.summary,
                            onClick = { if (!selected) choose(choice.route) },
                            trailing = { RadioButton(selected, { if (!selected) choose(choice.route) }) },
                            below = skip?.let { { SkipNote(it) } },
                            highlight = selected,
                            iconShape = if (selected) AppTheme.shapes.tile else null,
                        )
                    }
                }
            }
            if (vitian.available && !isDemo) {
                item(key = "vitian") {
                    ListGroup("Backup session", Modifier.animateItem()) {
                        GroupItem(
                            "VITian backup",
                            "connection.vitian",
                            Lucide.ShieldCheck,
                            vitianStatusLabel(vitian),
                            onClick = { nav.push(Route.Screen(VITIAN_BACKUP)) },
                            trailing = { Chevron() },
                            tone = if (vitian.status is VitianStatus.Expired) AppTheme.tones.warning else null,
                            on = vitian.enabled && vitian.status is VitianStatus.Connected,
                        )
                    }
                }
            }
        }
    }
}

private fun vitianStatusLabel(vitian: VitianBackup): String = when (vitian.status) {
    VitianStatus.Disconnected -> "Off"
    is VitianStatus.AwaitingOtp -> "Waiting for code"
    is VitianStatus.Connected -> if (vitian.enabled) "Connected" else "Paused"
    is VitianStatus.Expired -> "Session expired"
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun RouteHero(status: RouteStatus, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val route = status.chosen
    val first = when (route) {
        VtopRoute.DIRECT -> null
        VtopRoute.PROXY -> "6× smaller"
    }
    Column(
        modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).clip(MaterialTheme.shapes.extraLarge)
            .background(tones.accentTone.subtle).heroCookie().padding(18.dp).testTag("connection.hero"),
    ) {
        Text("Current mode", style = MaterialTheme.typography.labelLarge, color = tones.accentTone.onSubtle)
        Text(route.title(), style = MaterialTheme.typography.headlineSmallEmphasized, color = scheme.onSurface)
        Row(Modifier.fillMaxWidth().padding(vertical = 16.dp)) {
            PathNode(Lucide.Smartphone, "This phone", CircleShape)
            PathLink(first)
            PathNode(Lucide.Server, "Vitap Mate", MaterialShapes.Cookie7Sided.toShape(), dim = route == VtopRoute.DIRECT)
            PathLink(null)
            PathNode(Lucide.School, "VTOP", CircleShape)
        }
        val last = status.lastUse
        val now by rememberNow()
        val ago = remember(now, last) { last?.let { ago(it.at) } }
        Row(
            Modifier.fillMaxWidth().background(AppTheme.colors.card, MaterialTheme.shapes.large).padding(horizontal = 12.dp, vertical = 10.dp).testTag("connection.last_used"),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Dot(size = 8.dp, color = if (last != null) tones.success.base else scheme.outlineVariant)
            Text(
                if (last != null && ago != null) "Last refresh: ${last.route.title()}, $ago" else "No refreshes yet since opening the app",
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurface,
            )
        }
    }
}

@Composable
private fun PathNode(icon: ImageVector, label: String, shape: Shape, dim: Boolean = false) {
    val scheme = MaterialTheme.colorScheme
    val alpha = if (dim) 0.38f else 1f
    Column(Modifier.width(64.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(5.dp)) {
        // Opaque even when dim, so the link behind it stays hidden.
        Box(Modifier.size(40.dp).background(AppTheme.colors.card, shape), Alignment.Center) {
            Icon(icon, null, Modifier.size(20.dp), tint = scheme.onSurface.copy(alpha = alpha))
        }
        Text(label, style = MaterialTheme.typography.labelSmall, color = AppTheme.tones.accentTone.onSubtle.copy(alpha = alpha), textAlign = TextAlign.Center)
    }
}

@Composable
private fun RowScope.PathLink(label: String?) {
    val accent = AppTheme.tones.accent
    Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(
            Modifier.fillMaxWidth().height(40.dp).drawBehind {
                val y = size.height / 2
                val stroke = 3.dp.toPx()
                drawLine(
                    accent,
                    Offset(-4.dp.toPx(), y),
                    Offset(size.width + 4.dp.toPx(), y),
                    stroke,
                    StrokeCap.Round,
                )
            },
        )
        label?.let { Text(it, style = MaterialTheme.typography.labelSmall, color = accent, maxLines = 1) }
    }
}

@Composable
private fun SkipNote(skip: SkippedRoute) {
    val warning = AppTheme.tones.warning
    val until = DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(skip.until * 1000))
    Row(
        Modifier.padding(top = 8.dp).fillMaxWidth().background(warning.subtle, AppTheme.shapes.tile).padding(horizontal = 11.dp, vertical = 9.dp)
            .testTag("connection.skipped.${skip.route.name.lowercase()}"),
        horizontalArrangement = Arrangement.spacedBy(9.dp),
    ) {
        Icon(Lucide.TriangleAlert, null, Modifier.size(16.dp).padding(top = 1.dp), tint = warning.base)
        Column {
            Text("Skipped until $until", style = MaterialTheme.typography.labelLarge, color = warning.onSubtle)
            Text(skip.reason, style = MaterialTheme.typography.bodySmall, color = warning.onSubtle)
        }
    }
}
