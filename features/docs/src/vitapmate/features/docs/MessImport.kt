package vitapmate.features.docs

import vitapmate.data.AppScope
import vitapmate.data.offMain
import android.content.ActivityNotFoundException
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.CalendarClock
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.FileX
import com.composables.icons.lucide.Leaf
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.Utensils
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.core.DocKind
import vitapmate.core.Meal
import vitapmate.core.MessIssue
import vitapmate.core.MessKind
import vitapmate.core.MessPreview
import vitapmate.core.MessTable
import vitapmate.data.AppCore
import vitapmate.data.Docs
import vitapmate.data.MessTimings
import vitapmate.data.attempt
import vitapmate.data.clockMs
import vitapmate.data.messTables
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.AppSheet
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.Space
import vitapmate.ui.clock
import vitapmate.ui.formatDay
import vitapmate.ui.is24Hour
import vitapmate.ui.monthName
import vitapmate.ui.showToast

/** What the mess import reads: a picked or [shared] file not in Docs yet, or a document already there. */
internal sealed interface MessFile {
    data class Picked(val uri: Uri, val shared: Boolean) : MessFile

    data class Saved(val doc: Doc) : MessFile
}

/**
 * The one way a mess menu is added: from the Mess screen and tab, Docs, a long press on a
 * document, or a file shared from another app. Nothing is copied into Docs until the student
 * saves (or keeps the file there).
 */
object MessImport {
    internal var file by mutableStateOf<MessFile?>(null)
    internal var picking by mutableStateOf(false)

    /** Opens the file picker, then the import sheet. */
    fun pick() {
        picking = true
    }

    /** A file another app shared with, or opened in, Vitap Mate. */
    fun shared(uri: Uri) {
        file = MessFile.Picked(uri, shared = true)
    }

    internal fun show(doc: Doc) {
        file = MessFile.Saved(doc)
    }
}

/** The import's picker and sheet, drawn once by the app; [onShared] runs after a shared file is saved as the menu. */
@Composable
fun MessImportHost(onShared: () -> Unit) {
    // Outlives the sheet: a save carries on after it closes.
    val scope = rememberCoroutineScope()
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        uri?.let { MessImport.file = MessFile.Picked(it, shared = false) }
    }
    LaunchedEffect(MessImport.picking) {
        if (!MessImport.picking) return@LaunchedEffect
        MessImport.picking = false
        try {
            picker.launch(pickable)
        } catch (_: ActivityNotFoundException) {
            showToast("Can't pick a file", "This phone has no app to choose files with.")
        }
    }
    MessImport.file?.let { file -> key(file) { MessImportSheet(file, scope, onShared) { MessImport.file = null } } }
}

/** What the sheet has read: the file staged in the cache (a picked one), its sheets and Rust's preview. */
private class Read(val staged: Docs.Staged?, val tables: List<MessTable>?, val preview: MessPreview)

/** A blocking issue, else null (an old month can still be saved). */
private val MessPreview.blocking: MessIssue? get() = issue?.takeIf { sheets.isEmpty() }

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun MessImportSheet(file: MessFile, scope: CoroutineScope, onShared: () -> Unit, onDismiss: () -> Unit) {
    val context = LocalContext.current
    var read by remember { mutableStateOf<Read?>(null) }
    // Set once a save or keep takes the staged file over (it deletes it when done).
    var handedOver by remember { mutableStateOf(false) }
    val shared = file is MessFile.Picked && file.shared
    DisposableEffect(Unit) { onDispose { if (!handedOver) read?.staged?.file?.let { AppScope.launch { offMain("docs", "staged delete") { it.delete() } } } } }

    /** Saves the file into Docs (a picked one) and, with [asMenu], makes it the menu with [tables] and [sheet]. */
    fun finish(asMenu: Boolean, tables: List<MessTable>?, sheet: String?) {
        val r = read ?: return
        handedOver = true
        onDismiss()
        scope.launch {
            attempt {
                flow("mess.import.save") { f ->
                    val doc = when (file) {
                        is MessFile.Saved -> file.doc
                        is MessFile.Picked -> r.staged?.let { Docs.save(it.name, it.mime, it.file, "import", flow = f) } ?: return@flow
                    }
                    if (asMenu) Docs.useAsMessMenu(doc.id, tables, sheet)
                    Log.info(SRC, if (asMenu) "mess menu saved" else "kept in docs", f, mapOf("kind" to doc.kind.name, "table" to "${tables != null}", "shared" to "$shared"))
                    when {
                        asMenu && shared -> onShared()
                        !asMenu && file is MessFile.Picked -> showToast("Added to Docs", "It's with your other files.")
                    }
                }
            }.onFailure { e ->
                Log.warn(SRC, "mess import failed: ${e::class.simpleName}")
                showToast("Couldn't save that file", "Please try again.")
            }
            withContext(Dispatchers.IO) { r.staged?.file?.delete() }
        }
    }

    LaunchedEffect(file) {
        attempt {
            flow("mess.import") { f ->
                val (staged, name) = when (file) {
                    is MessFile.Picked -> Docs.stage(context, file.uri).let { it to it.name }
                    is MessFile.Saved -> null to file.doc.file
                }
                val tables = withContext(Dispatchers.IO) {
                    staged?.let { messTables(it.file) } ?: (file as? MessFile.Saved)?.let { attempt { messTables(it.doc) }.getOrNull() }
                }
                val preview = withContext(Dispatchers.IO) { AppCore.await().previewMessMenu(f, tables, name, clockMs()) }
                Log.info(SRC, "mess import read", f, mapOf("sheets" to "${preview.sheets.size}", "issue" to "${preview.issue}", "shared" to "$shared"))
                Read(staged, tables, preview)
            }
        }.onSuccess { r ->
            read = r
            // A shared file that isn't a menu goes into Docs as it is.
            if (shared && r.preview.blocking != null) finish(asMenu = false, tables = null, sheet = null)
        }.onFailure { e ->
            Log.warn(SRC, "mess import unreadable: ${e::class.simpleName}")
            showToast("Couldn't open that file", "Please try another file.")
            onDismiss()
        }
    }

    AppSheet(onDismiss, "mess.import", containerColor = MaterialTheme.colorScheme.surface) {
        CompositionLocalProvider(LocalContentPadding provides PaddingValues()) {
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(horizontal = Space.xl).padding(bottom = Space.md)) {
                val r = read
                val issue = r?.preview?.blocking
                when {
                    r == null || (shared && issue != null) -> Column(Modifier.fillMaxWidth().padding(vertical = Space.xl), horizontalAlignment = Alignment.CenterHorizontally) {
                        LoadingIndicator()
                        Text("Reading the menu…", Modifier.padding(top = Space.md), style = MaterialTheme.typography.bodyLarge)
                    }
                    issue != null -> Problem(
                        issue,
                        isPhoto = r.staged?.name?.let { vitapmate.core.docKindOf(it) == DocKind.IMAGE } ?: ((file as? MessFile.Saved)?.doc?.kind == DocKind.IMAGE),
                        onAnother = { onDismiss(); MessImport.pick() },
                        onKeep = { finish(asMenu = false, tables = null, sheet = null) },
                        onShowAsMenu = { finish(asMenu = true, tables = null, sheet = null) },
                    )
                    else -> Preview(r.preview, onCancel = onDismiss) { sheet -> finish(asMenu = true, tables = r.tables, sheet = sheet) }
                }
            }
        }
    }
}

/** The menu as it would be: month, which mess, a sample meal, the timings; saved only on Save. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Preview(preview: MessPreview, onCancel: () -> Unit, onSave: (sheet: String?) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val h24 = is24Hour()
    var picked by remember { mutableIntStateOf(preview.suggested.toInt().coerceIn(0, preview.sheets.lastIndex)) }
    var meal by remember { mutableStateOf(Meal.LUNCH) }
    var timings by remember { mutableStateOf(false) }
    val sheet = preview.sheets[picked]
    val month = preview.month
    Text(
        if (month != null) "${monthName(month)} ${preview.year} menu" else "Mess menu",
        style = MaterialTheme.typography.headlineSmallEmphasized,
    )
    Text(
        "${preview.days} days · ${preview.sheets.size} ${if (preview.sheets.size == 1) "menu" else "menus"}",
        style = MaterialTheme.typography.bodyMedium,
        color = scheme.onSurfaceVariant,
    )
    (preview.issue as? MessIssue.OldMonth)?.let {
        Row(Modifier.padding(top = Space.sm), verticalAlignment = Alignment.CenterVertically) {
            Icon(Lucide.CalendarClock, null, Modifier.size(16.dp), tint = scheme.error)
            Spacer(Modifier.width(Space.sm))
            Text("This is the ${monthName(it.menuMonth)} menu, which has ended.", style = MaterialTheme.typography.bodyMedium, color = scheme.error)
        }
    }
    if (preview.sheets.size > 1) {
        Text("Which mess do you eat in?", Modifier.padding(top = Space.lg, bottom = Space.sm), style = MaterialTheme.typography.titleSmall)
        ConnectedChoice(
            preview.sheets.indices.toList(),
            picked,
            onSelect = { picked = it },
            tag = "mess.import.sheet",
            key = { "$it" },
            label = { preview.sheets[it].name },
            icon = { kindIcon(preview.sheets[it].kind) },
        )
    }
    // A sample meal, so the student sees it reads right.
    val window = MessTimings.windows[meal.ordinal]
    val day = if (preview.sampleToday) "Today" else if (month != null) formatDay(epochDay(preview.year, month, sheet.sampleDay), "d MMMM") else "Day ${sheet.sampleDay}"
    Column(Modifier.fillMaxWidth().padding(top = Space.lg).background(scheme.surfaceContainerHigh, MaterialTheme.shapes.extraLarge).padding(Space.lg).testTag("mess.import.sample")) {
        Text("$day · ${meal.label()} · ${clock(window.start, h24)} – ${clock(window.end, h24)}", style = MaterialTheme.typography.titleSmall)
        val items = sheet.sample.firstOrNull { it.meal == meal }?.items.orEmpty()
        Spacer(Modifier.height(Space.md))
        if (items.isEmpty()) {
            Text("Nothing listed", style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
        } else {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) { items.forEach { ItemPill(it, onLive = true) } }
        }
        ConnectedChoice(
            Meal.entries,
            meal,
            onSelect = { meal = it },
            tag = "mess.import.meal",
            key = { it.name.lowercase() },
            label = { it.label() },
            modifier = Modifier.padding(top = Space.md),
            icon = ::mealIcon,
            iconOnly = true,
        )
    }
    Row(Modifier.fillMaxWidth().padding(top = Space.md), verticalAlignment = Alignment.CenterVertically) {
        Icon(Lucide.Clock, null, Modifier.size(18.dp), tint = scheme.onSurfaceVariant)
        Column(Modifier.weight(1f).padding(start = Space.md)) {
            Text("Mess timings", style = MaterialTheme.typography.bodyLarge)
            Text(messTimingsSummary(), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
        }
        TextButton({ timings = true }, Modifier.testTag("mess.import.timings")) { Text("Edit") }
    }
    preview.replaces?.let {
        Text(
            "Replaces ${it.month?.let { m -> "the ${monthName(m)}" } ?: "your current"} menu. It stays in Docs.",
            Modifier.padding(top = Space.sm),
            style = MaterialTheme.typography.bodyMedium,
            color = scheme.onSurfaceVariant,
        )
    }
    Button({ onSave(sheet.name) }, Modifier.fillMaxWidth().padding(top = Space.lg).testTag("mess.import.save")) { Text("Save menu") }
    TextButton(onCancel, Modifier.fillMaxWidth().testTag("mess.import.cancel")) { Text("Cancel") }
    if (timings) MessTimingsSheet { timings = false }
}

private fun kindIcon(kind: MessKind) = when (kind) {
    MessKind.REGULAR -> Lucide.Utensils
    MessKind.SPECIAL -> Lucide.Sparkles
    MessKind.VEG -> Lucide.Leaf
}

/** Why the file isn't a menu to read, and what the student can do instead. */
@Composable
private fun Problem(issue: MessIssue, isPhoto: Boolean, onAnother: () -> Unit, onKeep: () -> Unit, onShowAsMenu: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val (title, body) = when (issue) {
        MessIssue.Document -> "We can't read meals from ${if (isPhoto) "a photo" else "a PDF"}" to "Show it as your menu anyway, or ask for the Excel file."
        MessIssue.NotXlsx -> "Can't read this kind of file" to
            "Ask whoever shared it, like your hostel group, for the Excel (.xlsx) file, or open it in Google Sheets and download it as Excel (.xlsx)."
        else -> "This doesn't look like a mess menu" to "Check it's the monthly menu from your hostel."
    }
    Column(Modifier.fillMaxWidth().padding(top = Space.sm).testTag("mess.import.problem"), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.size(64.dp).background(scheme.errorContainer, CircleShape), Alignment.Center) {
            Icon(Lucide.FileX, null, Modifier.size(28.dp), tint = scheme.onErrorContainer)
        }
        Text(title, Modifier.padding(top = Space.lg), style = MaterialTheme.typography.titleLargeEmphasized, textAlign = TextAlign.Center)
        Text(body, Modifier.padding(top = Space.sm), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant, textAlign = TextAlign.Center)
        Spacer(Modifier.height(Space.lg))
        if (issue == MessIssue.Document) {
            Button(onShowAsMenu, Modifier.fillMaxWidth().testTag("mess.import.show")) { Text("Show as menu") }
            OutlinedButton(onAnother, Modifier.fillMaxWidth()) { Text("Pick another file") }
        } else {
            Button(onAnother, Modifier.fillMaxWidth().testTag("mess.import.another")) { Text("Pick another file") }
            OutlinedButton(onKeep, Modifier.fillMaxWidth().testTag("mess.import.keep")) { Text("Keep in Docs") }
        }
    }
}
