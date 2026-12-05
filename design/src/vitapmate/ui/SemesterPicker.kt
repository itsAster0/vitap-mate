package vitapmate.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.Lucide
import vitapmate.data.SemesterChoice
import vitapmate.data.Settings
import vitapmate.observability.logAction

/**
 * The semester a screen shows, as a line under its title; a tap opens [SemesterList] in a sheet
 * to show another on this screen only (flow `<feature>.semester`, log src `ui.<feature>`). The
 * app's pick stays; the line takes the accent colour while another semester shows. Hidden with
 * Settings → Semester on pages off.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SemesterPicker(selected: String, feature: String, onSelect: (String) -> Unit) {
    if (!Settings.current.semesterPicker) return
    val semesters = SemesterChoice.semesters?.items.orEmpty()
    val shown = semesters.firstOrNull { it.id == selected } ?: return
    val picked = semesters.firstOrNull { it.id == SemesterChoice.selected }
    var open by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val scope = rememberCoroutineScope()
    val label = listOf(shortSemesterName(shown), shown.note).filter { it.isNotBlank() }.joinToString(" ")
    val color = if (shown == picked) MaterialTheme.colorScheme.onSurfaceVariant else AppTheme.tones.accentTone.base
    Row(
        Modifier
            .padding(horizontal = Space.sm)
            .clip(MaterialTheme.shapes.small)
            .clickable(onClickLabel = "Show another semester") { haptics.tick(); open = true }
            .padding(horizontal = Space.sm, vertical = 6.dp)
            .testTag("$feature.semester"),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.xs),
    ) {
        Text(label, style = MaterialTheme.typography.titleMedium, color = color, maxLines = 1)
        Icon(Lucide.ChevronDown, null, Modifier.size(18.dp), tint = color)
    }
    if (!open) return
    AppSheet({ open = false }, "$feature.semester.sheet", rememberAppSheetState(halfStop = true)) {
        Column(Modifier.padding(horizontal = 24.dp)) {
            Text("Show semester", style = MaterialTheme.typography.titleLarge)
            Text(
                "Only changes this screen. Other screens stay on ${picked?.let(::shortSemesterName) ?: "your current semester"}.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        SemesterList(
            semesters,
            selected,
            onSelect = { id ->
                open = false
                if (id != selected) {
                    onSelect(id)
                    scope.logAction("$feature.semester", "ui.$feature", "semester $id", mapOf("semester" to id))
                }
            },
            // Full height, as in SemesterSheet: a shorter list left the sheet settling and eating taps.
            Modifier.fillMaxHeight(),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp),
        )
    }
}
