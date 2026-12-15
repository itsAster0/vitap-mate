package vitapmate.features.timetable

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.AtSign
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Mail
import com.composables.icons.lucide.MapPin
import com.composables.icons.lucide.User
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.FacultyDetail
import vitapmate.data.AppCore
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.data.problemOf
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.observability.logAction
import vitapmate.ui.FacultyDetailSheet
import vitapmate.ui.IconAction
import vitapmate.ui.asMember
import vitapmate.ui.rememberCopy
import vitapmate.ui.rememberOpenLink
import vitapmate.ui.tappable

/**
 * The class's faculty: the name as VTOP's timetable writes it, with their cabin and email once
 * saved. A tap opens their details, fetched first when they aren't saved yet. [onLeave] closes the
 * class sheet when the details lead to another screen.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun FacultyTile(name: String, shape: Shape, modifier: Modifier = Modifier, onLeave: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    var empId by remember(name) { mutableStateOf<String?>(null) }
    var detail by remember(name) { mutableStateOf<FacultyDetail?>(null) }
    var fetching by remember(name) { mutableStateOf(false) }
    var note by remember(name) { mutableStateOf<String?>(null) }
    var open by remember(name) { mutableStateOf(false) }

    LaunchedEffect(name) {
        // Saved copies only; a failure is in the log already and leaves just the name.
        val found = attempt { coreFlow("timetable.faculty") { core, id -> core.lookupFaculty(id, name) } }.getOrNull() ?: return@LaunchedEffect
        empId = found.empId
        if (detail == null) detail = found.detail
    }

    fun show() {
        if (fetching) return
        note = null
        if (detail != null) {
            open = true
            scope.logAction("timetable.faculty.open", "ui.timetable", "open faculty", mapOf("saved" to "true"))
            return
        }
        fetching = true
        scope.launch {
            var flowId = ""
            try {
                attempt {
                    flow("timetable.faculty.open") { id ->
                        flowId = id
                        val known = empId
                        Log.info("ui.timetable", "open faculty", id, mapOf("saved" to "false", "matched" to "${known != null}"))
                        withContext(Dispatchers.IO) {
                            val core = AppCore.await()
                            if (known != null) core.fetchFacultyDetail(id, known) else core.fetchFacultyForName(id, name)
                        }
                    }
                }.onSuccess {
                    detail = it
                    if (it != null) open = true else note = "VTOP's faculty list has no match for this name."
                }.onFailure { note = problemOf(it, flowId).message }
            } finally {
                fetching = false
            }
        }
    }

    SheetTile(
        Lucide.User,
        "Faculty",
        name,
        shape,
        modifier.tappable(::show, "Open faculty details", Role.Button).testTag("timetable.sheet.faculty"),
        trailing = {
            if (fetching) LoadingIndicator(Modifier.size(18.dp).testTag("timetable.sheet.faculty.loading"))
            else Icon(Lucide.ChevronRight, null, Modifier.size(18.dp), tint = scheme.onSurfaceVariant.copy(alpha = 0.7f))
        },
    ) {
        val cabin = detail?.cabin
        val email = detail?.email
        if (cabin != null || email != null) Spacer(Modifier.height(4.dp))
        cabin?.let { CopyLine(Lucide.MapPin, "Cabin $it", it, "Copy cabin", "timetable.sheet.faculty.cabin") }
        email?.let {
            val openLink = rememberOpenLink()
            Row(verticalAlignment = Alignment.CenterVertically) {
                CopyLine(Lucide.AtSign, it, it, "Copy email", "timetable.sheet.faculty.email", Modifier.weight(1f))
                IconAction(Lucide.Mail, { openLink("mailto:$it") }, "Send email", Modifier.testTag("timetable.sheet.faculty.mail"))
            }
        }
        note?.let {
            Text(
                it,
                Modifier.padding(top = 4.dp).testTag("timetable.sheet.faculty.note"),
                style = MaterialTheme.typography.bodySmall,
                color = scheme.onSurfaceVariant,
            )
        }
    }

    val shown = detail
    if (open && shown != null) {
        FacultyDetailSheet(
            shown.asMember(),
            "ui.timetable",
            onDismiss = { open = false },
            initial = shown,
            onFetched = { detail = it },
            onLeave = onLeave,
        )
    }
}

/** A line that copies [value] when tapped. */
@Composable
private fun CopyLine(icon: ImageVector, text: String, value: String, label: String, tag: String, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val copy = rememberCopy()
    Row(
        modifier.tappable({ copy(value) }, label, Role.Button).heightIn(min = 44.dp).testTag(tag),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, null, Modifier.size(14.dp), tint = scheme.onSurfaceVariant)
        Text(text, Modifier.weight(1f, fill = false), style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Icon(Lucide.Copy, null, Modifier.size(14.dp), tint = scheme.onSurfaceVariant)
    }
}
