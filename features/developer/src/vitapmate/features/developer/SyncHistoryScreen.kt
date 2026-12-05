package vitapmate.features.developer

import android.content.Context
import vitapmate.data.orNull
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.dp
import vitapmate.data.Settings
import vitapmate.data.epochDayOf
import vitapmate.data.minuteOf
import vitapmate.core.StepState
import vitapmate.ui.AppTheme
import vitapmate.ui.Corners
import vitapmate.ui.Page
import vitapmate.ui.SYNC_HISTORY
import vitapmate.ui.clock
import vitapmate.ui.formatDay
import vitapmate.ui.is24Hour

private const val BACKGROUND_SYNC = "Background sync"

@Composable
fun SyncHistoryScreen(
    nextRunAt: suspend (Context) -> Long?,
    setting: @Composable (@Composable ColumnScope.(on: Boolean) -> Unit) -> Unit,
) {
    val context = LocalContext.current
    val all = rememberAllRuns(older = true)
    val runs = remember(all) { all?.filter { it.title == BACKGROUND_SYNC } }
    val unfolded = remember { mutableStateListOf<String>() }
    val s = Settings.current
    val next by produceState<Long?>(null, s.backgroundSync, s.syncHours) { value = orNull { nextRunAt(context) } }
    val last = runs?.firstOrNull { !it.running }
    val card = AppTheme.colors.card
    val h24 = is24Hour()
    Page("Sync history", SYNC_HISTORY) { padding ->
        LazyColumn(contentPadding = padding, verticalArrangement = Arrangement.spacedBy(RUN_GAP)) {
            item("setting") {
                setting { on ->
                    Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        SyncStat("Last check", "sync.last", last?.let { atText(it.startT, h24) } ?: "None yet", last?.steps?.lastOrNull()?.let { s -> if (s.state == StepState.SKIPPED) "Skipped: ${s.reason}" else s.label })
                        if (on) SyncStat("Next check", "sync.next", next?.let { atText(it, h24) } ?: "Once the phone is online", null)
                    }
                    val from = last?.startT
                    val to = next
                    if (on && from != null && to != null && to > from) {
                        val done = ((System.currentTimeMillis() - from).toFloat() / (to - from)).coerceIn(0f, 1f)
                        LinearProgressIndicator({ done }, Modifier.fillMaxWidth().padding(top = 12.dp).testTag("sync.progress"), drawStopIndicator = {})
                    }
                }
            }
            runItems(runs, Int.MAX_VALUE, card, inset = 16.dp, empty = "No checks yet", unfolded = unfolded)
        }
    }
}

@Composable
private fun RowScope.SyncStat(label: String, tag: String, value: String, note: String?) {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.weight(1f).background(AppTheme.colors.card, Corners.inset).testTag(tag).padding(horizontal = 12.dp, vertical = 11.dp)) {
        Text(label, style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
        Text(value, style = MaterialTheme.typography.titleSmall, color = scheme.onSurface)
        note?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant) }
    }
}

private fun atText(t: Long, h24: Boolean): String {
    val day = epochDayOf(t)
    val name = when (day - epochDayOf(System.currentTimeMillis())) {
        0 -> "Today"
        1 -> "Tomorrow"
        -1 -> "Yesterday"
        else -> formatDay(day, "EEE d MMM")
    }
    return "$name ${clock(minuteOf(t), h24)}"
}
