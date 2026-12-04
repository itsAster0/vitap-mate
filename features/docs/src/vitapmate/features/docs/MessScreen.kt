package vitapmate.features.docs

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowLeftRight
import com.composables.icons.lucide.CalendarClock
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.EllipsisVertical
import com.composables.icons.lucide.FilePlus
import com.composables.icons.lucide.FileSpreadsheet
import com.composables.icons.lucide.Files
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Share2
import com.composables.icons.lucide.Utensils
import kotlinx.coroutines.launch
import vitapmate.core.MessPhase
import vitapmate.core.MessSource
import vitapmate.core.MessToday
import vitapmate.data.Docs
import vitapmate.data.MessTimings
import vitapmate.data.clockMs
import vitapmate.data.coreFlow
import vitapmate.data.messToday
import vitapmate.data.orNull
import vitapmate.observability.logAction
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.LocalOpenDetail
import vitapmate.ui.Space
import vitapmate.ui.formatDay
import vitapmate.ui.monthName
import vitapmate.ui.rememberNow

/** Taps of "Later", so every view of the menu asks Rust again. */
private var snoozes by mutableIntStateOf(0)

/**
 * Rust's mess menu, asked again each minute and when the documents, the picked mess or the
 * timings change; null until the first answer. The last answer stays while the next is read.
 */
@Composable
internal fun rememberMessToday(): MessToday? {
    val now by rememberNow()
    var today by remember { mutableStateOf<MessToday?>(null) }
    val docs = Docs.docs
    val sheet = MessTimings.sheet
    LaunchedEffect(now, docs, sheet, Docs.isLoaded, snoozes) {
        if (!Docs.isLoaded) return@LaunchedEffect
        orNull { coreFlow("mess.today") { c, f -> messToday(c, f, clockMs()) } }?.let { today = it }
    }
    return today
}

/** The mess menu in use (the Mess screen and the Mess or exams tab); how to add one while there is none. */
@Composable
fun MessMenu() {
    val today = rememberMessToday() ?: return Loading()
    Box(Modifier.fillMaxSize().testTag("mess.menu")) {
        when (today) {
            MessToday.NoMenu -> MessEmpty()
            // Read once by `messToday`; the next answer is the menu.
            is MessToday.Unread -> Loading()
            is MessToday.Set -> when (val source = today.source) {
                // A new menu opens on its own today.
                is MessSource.Table -> key(today.doc.id) { MessMenuView(source.menu, source.sheet.toInt(), inTab = true) { PhaseCard(today.phase) } }
                MessSource.Document -> Column {
                    Hint(
                        Lucide.FileSpreadsheet,
                        "Showing your menu as a file",
                        "Ask your hostel group, or whoever shared it, for the Excel file to see today's meals here.",
                        Modifier.padding(horizontal = Space.md, vertical = Space.sm),
                    )
                    Box(Modifier.weight(1f)) { DocContent(today.doc, embedded = false) }
                }
            }
        }
    }
}

/** The menu marked in Docs as a spreadsheet, drawn in Docs' viewer: the full month, or with [compact] the meal up next. */
@Composable
internal fun ActiveMessMenu(compact: Boolean, inTab: Boolean) {
    val today = rememberMessToday() ?: return Loading()
    val table = (today as? MessToday.Set)?.source as? MessSource.Table ?: return Loading()
    val sheet = table.menu.sheets[table.sheet.toInt().coerceIn(0, table.menu.sheets.lastIndex)]
    if (compact) UpNext(table.menu, sheet) else MessMenuView(table.menu, table.sheet.toInt(), inTab)
}

/** The Mess screen's bar: Switch mess (more than one sheet) and the overflow (timings, replace, the file in Docs). */
@Composable
internal fun MessActions() {
    val set = rememberMessToday() as? MessToday.Set ?: return
    val scope = rememberCoroutineScope()
    val opener = LocalOpenDetail.current
    var switching by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    var timings by remember { mutableStateOf(false) }
    val table = set.source as? MessSource.Table
    if (table != null && table.menu.sheets.size > 1) {
        Box {
            IconButton({ switching = true }, Modifier.testTag("mess.switch")) { Icon(Lucide.ArrowLeftRight, "Switch mess") }
            DropdownMenu(switching, { switching = false }) {
                table.menu.sheets.forEachIndexed { i, sheet ->
                    DropdownMenuItem(
                        { Text(sheet.name) },
                        {
                            switching = false
                            MessTimings.sheet = sheet.name
                            scope.logAction("mess.switch", SRC, "mess switched")
                        },
                        Modifier.testTag("mess.switch.$i"),
                        trailingIcon = { if (i == table.sheet.toInt()) Icon(Lucide.Check, "Picked") },
                    )
                }
            }
        }
    }
    Box {
        IconButton({ more = true }, Modifier.testTag("mess.more")) { Icon(Lucide.EllipsisVertical, "More") }
        DropdownMenu(more, { more = false }) {
            DropdownMenuItem({ Text("Mess timings") }, { more = false; timings = true }, leadingIcon = { Icon(Lucide.Clock, null) })
            DropdownMenuItem({ Text("Replace menu") }, { more = false; MessImport.pick() }, Modifier.testTag("mess.replace"), leadingIcon = { Icon(Lucide.FilePlus, null) })
            DropdownMenuItem({ Text("Open in Docs") }, { more = false; opener.open(docsFeature.id, set.doc.id, set.doc.name) }, leadingIcon = { Icon(Lucide.Files, null) })
        }
    }
    if (timings) MessTimingsSheet { timings = false }
}

/** No menu yet: what it gives, the one button that adds it, and where the file comes from. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun MessEmpty() {
    val scheme = MaterialTheme.colorScheme
    var timings by remember { mutableStateOf(false) }
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = Space.xl).padding(top = Space.xl)
            .padding(LocalContentPadding.current).testTag("mess.empty"),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(112.dp).background(scheme.tertiaryContainer, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
            Icon(Lucide.Utensils, null, Modifier.size(44.dp), tint = scheme.onTertiaryContainer)
        }
        Spacer(Modifier.height(Space.xl))
        Text("Your hostel mess menu", style = MaterialTheme.typography.headlineSmallEmphasized, textAlign = TextAlign.Center)
        Spacer(Modifier.height(Space.sm))
        Text(
            "See today's breakfast, lunch, snacks and dinner, and what's on right now.",
            style = MaterialTheme.typography.bodyLarge,
            color = scheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(Space.lg))
        AddMenuButton("Add mess menu", Modifier.testTag("mess.add"))
        Spacer(Modifier.height(Space.xl))
        // How it gets here, as one segmented list.
        Column(Modifier.fillMaxWidth().clip(MaterialTheme.shapes.extraLarge), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
            STEPS.forEach { (icon, title, body) ->
                Row(
                    Modifier.fillMaxWidth().clip(ListItemDefaults.segmentedShapes(1, 3).shape).background(scheme.surfaceContainer).padding(Space.md),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(Modifier.size(40.dp).background(scheme.secondaryContainer, CircleShape), Alignment.Center) {
                        Icon(icon, null, Modifier.size(20.dp), tint = scheme.onSecondaryContainer)
                    }
                    Column(Modifier.weight(1f).padding(start = Space.md)) {
                        Text(title, style = MaterialTheme.typography.bodyLarge)
                        Text(body, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
                    }
                }
            }
        }
        Spacer(Modifier.height(Space.md))
        TextButton({ timings = true }, Modifier.testTag("mess.timings")) {
            Icon(Lucide.Clock, null, Modifier.size(16.dp))
            Spacer(Modifier.width(Space.sm))
            Text("Mess timings ${messTimingsSummary()}")
        }
        Spacer(Modifier.height(Space.xl))
    }
    if (timings) MessTimingsSheet { timings = false }
}

/** Where a menu comes from, step by step: icon, title, how. */
private val STEPS: List<Triple<ImageVector, String, String>> = listOf(
    Triple(Lucide.FileSpreadsheet, "Find the menu file", "From your hostel group, email or anywhere it's shared"),
    Triple(Lucide.Share2, "Share it to Vitap Mate", "From that app's Share button, or tap Add mess menu"),
    Triple(Lucide.Check, "Pick your mess", "Regular or Special, change it any time"),
)

/** The filled button that opens the file picker for a menu. */
@Composable
private fun AddMenuButton(label: String, modifier: Modifier = Modifier) {
    Button(MessImport::pick, modifier) {
        Icon(Lucide.FilePlus, null, Modifier.size(18.dp))
        Spacer(Modifier.width(Space.sm))
        Text(label, maxLines = 1)
    }
}

/** The month's end above the menu: ended (until snoozed), ending soon, or not started yet. */
@Composable
private fun PhaseCard(phase: MessPhase) {
    val scheme = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    when (phase) {
        MessPhase.Ready -> Unit
        is MessPhase.Ended -> if (phase.remind) {
            val next = monthName(phase.menuMonth % 12 + 1)
            Column(
                Modifier.fillMaxWidth().padding(bottom = Space.md).background(scheme.tertiaryContainer, MaterialTheme.shapes.extraLarge).padding(Space.lg)
                    .testTag("mess.ended"),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Lucide.CalendarClock, null, Modifier.size(22.dp), tint = scheme.onTertiaryContainer)
                    Spacer(Modifier.width(Space.md))
                    Text("$next's menu isn't here yet", style = MaterialTheme.typography.titleMediumEmphasized, color = scheme.onTertiaryContainer)
                }
                Text(
                    "Your ${monthName(phase.menuMonth)} menu ended. Add the new one when your hostel shares it.",
                    Modifier.padding(top = Space.sm),
                    style = MaterialTheme.typography.bodyMedium,
                    color = scheme.onTertiaryContainer,
                )
                // Wraps the button under the text one on a narrow screen rather than its label onto three lines.
                FlowRow(Modifier.fillMaxWidth().padding(top = Space.md), horizontalArrangement = Arrangement.spacedBy(Space.sm, Alignment.End), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
                    TextButton({
                        scope.launch {
                            orNull { coreFlow("mess.snooze") { c, f -> c.messSnooze(f, clockMs()) } }
                            snoozes++
                        }
                    }, Modifier.testTag("mess.snooze")) { Text("Later") }
                    AddMenuButton("Add menu")
                }
            }
        }
        is MessPhase.EndsSoon -> Quiet("This menu ends on ${formatDay(phase.lastDay, "d MMM")}", "Add menu")
        is MessPhase.NotStarted -> Quiet("This menu starts on ${formatDay(phase.startsDay, "d MMM")}", null)
    }
}

/** A quieter line above the menu, with an optional add button. */
@Composable
private fun Quiet(text: String, add: String?) {
    Row(
        Modifier.fillMaxWidth().padding(bottom = Space.md).background(MaterialTheme.colorScheme.surfaceContainerHigh, MaterialTheme.shapes.extraLarge)
            .padding(start = Space.lg, end = Space.sm, top = Space.sm, bottom = Space.sm).heightIn(min = 40.dp).testTag("mess.phase"),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(Lucide.CalendarClock, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.width(Space.md))
        Text(text, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        add?.let { TextButton(MessImport::pick) { Text(it) } }
    }
}

/** A tinted note: icon, title and what to do. */
@Composable
private fun Hint(icon: ImageVector, title: String, body: String, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(modifier.fillMaxWidth().background(scheme.surfaceContainerHigh, MaterialTheme.shapes.extraLarge).padding(Space.lg)) {
        Icon(icon, null, Modifier.size(20.dp), tint = scheme.onSurfaceVariant)
        Spacer(Modifier.width(Space.md))
        Column {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(body, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
        }
    }
}
