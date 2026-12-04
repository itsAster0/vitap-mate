package vitapmate.features.developer

import vitapmate.ui.rememberHaptics
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.ui.*
import com.composables.icons.lucide.Ban
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.LoaderCircle
import vitapmate.ui.nums
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Search
import com.composables.icons.lucide.Share2
import com.composables.icons.lucide.SquareActivity
import com.composables.icons.lucide.X
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import vitapmate.observability.Inspector
import vitapmate.core.FlowSummary
import vitapmate.core.LogLevel
import vitapmate.ui.EmptyView
import vitapmate.ui.GroupItem
import vitapmate.ui.INSPECTOR
import vitapmate.ui.LocalNav
import vitapmate.ui.OutcomeChip
import vitapmate.ui.Page
import vitapmate.ui.Route
import vitapmate.ui.outcomeTone

fun clock(t: Long): String = SimpleDateFormat("HH:mm:ss", Locale.ROOT).format(Date(t))

/** Settings → Inspector: every flow, newest first, searchable and filtered by level. */
@Composable
fun InspectorScreen() {
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var min by rememberSaveable { mutableStateOf(LogLevel.TRACE) }
    // A flow shows when one of its lines matches (its name is on its start line); the last list stays while the next is read.
    val listed by produceState(emptyList<FlowSummary>() to false, min, query) {
        Inspector.tail { it.flows(min, query.trim()) to it.hasFlows() }.collect { value = it }
    }
    val (shown, any) = listed
    Page("Inspector", INSPECTOR, actions = {
        IconButton({ scope.launch { shareLogs(context) } }, Modifier.testTag("inspector.share")) { Icon(Lucide.Share2, "Share the log file") }
    }) { padding ->
        LazyColumn(contentPadding = padding) {
            item {
                Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(
                        vitapmate.ui.rememberSyncedTextFieldState(query) { query = it },
                        Modifier.fillMaxWidth().testTag("inspector.search"),
                        placeholder = { Text("Search flows by name or id") },
                        leadingIcon = { Icon(Lucide.Search, null) },
                        trailingIcon = if (query.isEmpty()) null else ({ IconButton({ query = "" }) { Icon(Lucide.X, "Clear") } }),
                        lineLimits = TextFieldLineLimits.SingleLine,
                        shape = CircleShape,
                    )
                    LevelChips(min, "inspector.level") { min = it }
                }
            }
            if (shown.isEmpty()) {
                item {
                    if (!any) EmptyView(Lucide.SquareActivity, "No flows yet", message = "Flows appear here as the app works.")
                    else EmptyView(Lucide.Search, "No flows match", message = "Try another word or a lower level.")
                }
            }
            items(shown, key = { it.id }) { f ->
                Box(Modifier.padding(horizontal = 20.dp)) {
                val tone = outcomeTone(f.outcome)
                GroupItem(
                    f.name,
                    "inspector.flow.${f.id}",
                    supporting = "${clock(f.startT)} · ${f.id}",
                    onClick = { nav.push(Route.FlowLog(f.id)) },
                    // The outcome as a mark; its chip stays for anything but ok, which the tick says.
                    lead = {
                        Box(Modifier.size(34.dp).background(tone.subtle, CircleShape), Alignment.Center) {
                            val icon = when (f.outcome) {
                                null -> Lucide.LoaderCircle
                                "ok" -> Lucide.Check
                                "cancelled" -> Lucide.Ban
                                else -> Lucide.X
                            }
                            Icon(icon, f.outcome ?: "running", Modifier.size(16.dp), tint = tone.base)
                        }
                    },
                    below = if (f.outcome == "ok") null else ({ Box(Modifier.padding(top = 4.dp)) { OutcomeChip(f.outcome) } }),
                    // How long it took, so slow flows stand out.
                    trailing = f.ms?.let { ms ->
                        {
                            Box(
                                Modifier.defaultMinSize(minWidth = 56.dp, minHeight = 30.dp)
                                    .background(MaterialTheme.colorScheme.secondaryContainer, MaterialTheme.shapes.medium).padding(horizontal = 8.dp),
                                Alignment.Center,
                            ) {
                                Text("$ms ms", style = MaterialTheme.typography.labelMedium.nums(), color = MaterialTheme.colorScheme.onSecondaryContainer, maxLines = 1)
                            }
                        }
                    },
                )
                }
            }
        }
    }
}

/** Minimum level: All, Info, Warnings, Errors. */
@Composable
fun LevelChips(min: LogLevel, tag: String, onPick: (LogLevel) -> Unit) {
    val haptics = rememberHaptics()
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf(LogLevel.TRACE to "All", LogLevel.INFO to "Info", LogLevel.WARN to "Warnings", LogLevel.ERROR to "Errors").forEach { (level, label) ->
            FilterChip(min == level, { haptics.tick(); onPick(level) }, { Text(label) }, Modifier.testTag("$tag.${level.name.lowercase()}"))
        }
    }
}
