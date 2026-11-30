package vitapmate.features.docs

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.ui.draw.clip
import com.composables.icons.lucide.Coffee
import com.composables.icons.lucide.Cookie
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Moon
import com.composables.icons.lucide.Soup
import androidx.compose.runtime.*
import androidx.compose.ui.*
import kotlinx.coroutines.launch
import vitapmate.core.Meal
import vitapmate.core.MealWindow
import vitapmate.data.MessTimings
import vitapmate.observability.Log
import vitapmate.observability.logAction
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.Space
import vitapmate.ui.clock
import vitapmate.ui.is24Hour
import vitapmate.ui.nums
import vitapmate.ui.showToast
import vitapmate.ui.AppSheet
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

/** Start of each meal, breakfast to dinner: "7:15 · 12:30 · 4:30 · 7:15" (Settings' line). */
@Composable
fun messTimingsSummary(): String {
    val h24 = is24Hour()
    return Meal.entries.joinToString(" · ") { clock(MessTimings.windows[it.ordinal].start, h24).substringBefore(' ') }
}

/** Settings → Mess Timings: each meal's serving hours, which mark the meal on now in the mess menu. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalComposeUiApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun MessTimingsSheet(onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val h24 = is24Hour()
    var picking by remember { mutableStateOf<Pair<Meal, Boolean>?>(null) }
    val windows = MessTimings.windows
    val scheme = MaterialTheme.colorScheme
    fun log(what: String) = scope.logAction("settings.mess_timings", "ui.settings", "mess timings $what")

    AppSheet(onDismiss, "settings.mess_timings.sheet", containerColor = MaterialTheme.colorScheme.surface) {
        CompositionLocalProvider(LocalContentPadding provides PaddingValues()) {
            Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = Space.xl).padding(bottom = Space.md)) {
                Text("Mess Timings", Modifier.padding(bottom = Space.lg), style = MaterialTheme.typography.headlineSmallEmphasized)
                // One joined block: each meal with its icon and its start – end as a joined pair.
                Column(Modifier.clip(MaterialTheme.shapes.extraLarge), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                    Meal.entries.forEach { meal ->
                        Row(
                            Modifier.fillMaxWidth().clip(ListItemDefaults.segmentedShapes(1, 3).shape).background(scheme.surfaceContainerHigh).padding(horizontal = Space.md, vertical = Space.sm + 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            val icon = when (meal) {
                                Meal.BREAKFAST -> Lucide.Coffee
                                Meal.LUNCH -> Lucide.Soup
                                Meal.SNACKS -> Lucide.Cookie
                                Meal.DINNER -> Lucide.Moon
                            }
                            Box(Modifier.size(40.dp).background(scheme.secondaryContainer, CircleShape), Alignment.Center) {
                                Icon(icon, null, Modifier.size(20.dp), tint = scheme.onSecondaryContainer)
                            }
                            Text(meal.label(), Modifier.weight(1f).padding(horizontal = Space.md), style = MaterialTheme.typography.bodyLarge)
                            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                                TimeButton(clock(windows[meal.ordinal].start, h24), "settings.mess_timings.${meal.name.lowercase()}.start", start = true) { picking = meal to true }
                                TimeButton(clock(windows[meal.ordinal].end, h24), "settings.mess_timings.${meal.name.lowercase()}.end", start = false) { picking = meal to false }
                            }
                        }
                    }
                }
                OutlinedButton({ MessTimings.reset(); log("reset") }, Modifier.fillMaxWidth().padding(top = Space.lg).testTag("settings.mess_timings.reset")) {
                    Text("Reset to VIT-AP timings")
                }
            }
        }
    }
    picking?.let { (meal, start) ->
        val current = windows[meal.ordinal]
        val minute = if (start) current.start else current.end
        val state = rememberTimePickerState(minute / 60, minute % 60, h24)
        TimePickerDialog(
            onDismissRequest = { picking = null },
            confirmButton = {
                TextButton({
                    picking = null
                    val picked = state.hour * 60 + state.minute
                    val next = if (start) MealWindow(picked, current.end) else MealWindow(current.start, picked)
                    if (next.end > next.start) {
                        MessTimings.windows = windows.toMutableList().also { it[meal.ordinal] = next }
                        log("${meal.name} ${if (start) "start" else "end"}")
                    } else {
                        showToast("Check the times", "${meal.label()} has to end after it starts.")
                    }
                }, Modifier.testTag("settings.mess_timings.ok")) { Text("Save") }
            },
            title = { Text("${meal.label()} ${if (start) "starts" else "ends"}") },
            dismissButton = { TextButton({ picking = null }) { Text("Cancel") } },
        ) { TimePicker(state) }
    }
}

/** One end of a meal's joined start – end pair: the [start] one rounds its outer left side, the end one its right. */
@Composable
private fun TimeButton(label: String, tag: String, start: Boolean, onClick: () -> Unit) {
    val outer = 20.dp
    val inner = 6.dp
    FilledTonalButton(
        onClick,
        Modifier.width(96.dp).testTag(tag),
        shape = if (start) RoundedCornerShape(outer, inner, inner, outer) else RoundedCornerShape(inner, outer, outer, inner),
        colors = ButtonDefaults.filledTonalButtonColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLowest),
        contentPadding = PaddingValues(horizontal = Space.xs),
    ) {
        Text(label, style = MaterialTheme.typography.labelLarge.nums(), maxLines = 1)
    }
}
