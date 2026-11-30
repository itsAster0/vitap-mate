package vitapmate

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import vitapmate.ui.StatTile
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Share2
import kotlinx.coroutines.launch
import vitapmate.observability.Inspector
import vitapmate.core.FlowDetail
import vitapmate.core.LogLevel
import vitapmate.core.LogLine
import vitapmate.observability.Log
import vitapmate.ui.AppTheme
import vitapmate.ui.ToastTone
import vitapmate.ui.showToast
import vitapmate.ui.Corners

/** One flow: every Kotlin and Rust line it logged, in order, coloured by level. */
@Composable
fun FlowScreen(flow: String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var min by rememberSaveable { mutableStateOf(LogLevel.TRACE) }
    // Tailed, so a running flow's lines keep arriving.
    val detail by produceState<FlowDetail?>(null, flow, min) { Inspector.tail { it.flow(flow, min) }.collect { value = it } }
    val summary = detail?.summary
    LaunchedEffect(flow) { Log.info("ui.inspector", "open flow", flow) }
    val shown = detail?.lines.orEmpty()
    val name = summary?.name ?: flow
    Page(name, "inspector.flow", actions = {
        IconButton({ copy(context, flow, shown) }, Modifier.testTag("inspector.copy")) { Icon(Lucide.Copy, "Copy all lines") }
        IconButton({ scope.launch { shareLogs(context) } }, Modifier.testTag("inspector.share")) { Icon(Lucide.Share2, "Share the log file") }
    }) { padding ->
        SelectionContainer {
            LazyColumn(contentPadding = padding) {
                item {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Flow $flow", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        // Lines, time taken and outcome; a tile whose value isn't known yet is left out.
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            StatTile("${summary?.lines ?: 0u}", "Lines", Modifier.weight(1f))
                            summary?.ms?.let { StatTile("$it ms", "Took", Modifier.weight(1f)) }
                            summary?.outcome?.let { StatTile(it, "Outcome", Modifier.weight(1f), tone = outcomeTone(it)) }
                        }
                        RouteLine(detail?.route, detail?.fallback)
                        LevelChips(min, "inspector.flow.level") { min = it }
                    }
                }
                itemsIndexed(shown) { i, line -> LineRow(line, Modifier.testTag("inspector.line.$i")) }
            }
        }
    }
}

/** One line: a coloured edge by level, its time and source above the level and message, then its fields. */
@Composable
private fun LineRow(line: LogLine, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val route = line.msg == "route used" || line.msg.startsWith("route failed")
    val level = line.level
    val color = when (level) {
        LogLevel.ERROR -> scheme.error
        LogLevel.WARN -> AppTheme.palette.warning.base
        LogLevel.DEBUG -> scheme.onSurfaceVariant
        // The route switch's lines ("route used") stand out in the timeline.
        else -> if (route) scheme.primary else scheme.onSurface
    }
    val edge = when {
        level == LogLevel.ERROR -> scheme.error
        level == LogLevel.WARN -> AppTheme.palette.warning.base
        route -> scheme.primary
        else -> scheme.outlineVariant
    }
    val mono = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace, fontSize = 12.sp, lineHeight = 16.sp)
    val small = mono.copy(fontSize = 10.5.sp, lineHeight = 14.sp)
    Row(
        modifier.padding(horizontal = 16.dp, vertical = 2.dp).fillMaxWidth().height(IntrinsicSize.Min).clip(Corners.tight)
            .background(if (route) AppTheme.tones.accentTone.subtle else AppTheme.colors.card),
    ) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(edge))
        Column(Modifier.padding(start = 10.dp, end = 10.dp, top = 6.dp, bottom = 6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text("${clock(line.t)} · ${line.src}", style = small, color = scheme.onSurfaceVariant, maxLines = 1)
            Text(
                buildAnnotatedString {
                    withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append(line.level.name) }
                    append(" ")
                    append(line.msg)
                },
                style = mono,
                color = color,
            )
            if (line.fields.isNotEmpty()) {
                Text(
                    line.fields.entries.joinToString("  ") { (k, v) -> "$k=$v" },
                    Modifier.horizontalScroll(rememberScrollState()),
                    style = mono,
                    color = scheme.onSurfaceVariant,
                    softWrap = false,
                )
            }
        }
    }
}

private fun copy(context: Context, flow: String, lines: List<LogLine>) {
    val text = lines.joinToString("\n") { l ->
        "${clock(l.t)} ${l.level.name} ${l.src} ${l.msg}" + if (l.fields.isEmpty()) "" else " " + l.fields.entries.joinToString(" ") { (k, v) -> "$k=$v" }
    }
    context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("flow $flow", text))
    showToast("Copied", "${lines.size} lines of flow $flow", tone = ToastTone.Success)
}
