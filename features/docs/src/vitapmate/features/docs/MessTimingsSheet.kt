package vitapmate.features.docs

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.ui.draw.clip
import androidx.compose.runtime.*
import androidx.compose.ui.*
import vitapmate.core.Meal
import vitapmate.core.MealWindow
import vitapmate.data.MessTimings
import vitapmate.observability.logAction
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.Space
import vitapmate.ui.clock
import vitapmate.ui.is24Hour
import vitapmate.ui.nums
import vitapmate.ui.showToast
import vitapmate.ui.AppSheet
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ButtonVariant
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

@Composable
fun messTimingsSummary(): String {
    val h24 = is24Hour()
    return Meal.entries.joinToString(" · ") { clock(MessTimings.windows[it.ordinal].start, h24).substringBefore(' ') }
}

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
                Text("Mess timings", Modifier.padding(bottom = Space.lg), style = MaterialTheme.typography.headlineSmallEmphasized)
                Column(Modifier.clip(MaterialTheme.shapes.extraLarge), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                    Meal.entries.forEach { meal ->
                        Row(
                            Modifier.fillMaxWidth().clip(ListItemDefaults.segmentedShapes(1, 3).shape).background(scheme.surfaceContainerHigh).padding(horizontal = Space.md, vertical = Space.sm + 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Box(Modifier.size(40.dp).background(scheme.secondaryContainer, CircleShape), Alignment.Center) {
                                Icon(mealIcon(meal), null, Modifier.size(20.dp), tint = scheme.onSecondaryContainer)
                            }
                            Text(meal.label(), Modifier.weight(1f).padding(horizontal = Space.md), style = MaterialTheme.typography.bodyLarge)
                            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                                TimeButton(clock(windows[meal.ordinal].start, h24), "settings.mess_timings.${meal.name.lowercase()}.start") { picking = meal to true }
                                TimeButton(clock(windows[meal.ordinal].end, h24), "settings.mess_timings.${meal.name.lowercase()}.end") { picking = meal to false }
                            }
                        }
                    }
                }
                Button({ MessTimings.reset(); log("reset") }, Modifier.fillMaxWidth().padding(top = Space.lg).testTag("settings.mess_timings.reset"), variant = ButtonVariant.Outline) {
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
                Button({
                    picking = null
                    val picked = state.hour * 60 + state.minute
                    val next = if (start) MealWindow(picked, current.end) else MealWindow(current.start, picked)
                    if (next.end > next.start) {
                        MessTimings.windows = windows.toMutableList().also { it[meal.ordinal] = next }
                        log("${meal.name} ${if (start) "start" else "end"}")
                    } else {
                        showToast("Check the times", "${meal.label()} has to end after it starts.")
                    }
                }, Modifier.testTag("settings.mess_timings.ok"), variant = ButtonVariant.Ghost) { Text("Save") }
            },
            title = { Text("${meal.label()} ${if (start) "starts" else "ends"}") },
            dismissButton = { Button({ picking = null }, variant = ButtonVariant.Ghost) { Text("Cancel") } },
        ) { TimePicker(state) }
    }
}

@Composable
private fun TimeButton(label: String, tag: String, onClick: () -> Unit) {
    Button(
        onPress = onClick,
        modifier = Modifier.widthIn(min = 96.dp).testTag(tag),
        variant = ButtonVariant.Tonal,
        size = ButtonSize.Sm,
    ) {
        Text(label, style = MaterialTheme.typography.labelLarge.nums(), maxLines = 1)
    }
}
