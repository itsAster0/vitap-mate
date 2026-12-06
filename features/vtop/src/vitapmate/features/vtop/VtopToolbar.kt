package vitapmate.features.vtop

import vitapmate.ui.rememberHaptics
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowLeft
import com.composables.icons.lucide.EllipsisVertical
import com.composables.icons.lucide.House
import com.composables.icons.lucide.LockKeyhole
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Search
import com.composables.icons.lucide.Trash2
import vitapmate.ui.AppSwitch
import vitapmate.ui.IconAction
import vitapmate.ui.Space

internal data class VtopToggle(val tag: String, val label: String, val on: Boolean, val toggle: () -> Unit)

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun VtopToolbar(
    title: String,
    enabled: Boolean,
    onClose: () -> Unit,
    onSearch: () -> Unit,
    onHome: () -> Unit,
    saved: String?,
    onMenu: () -> Unit,
    onClearSaved: () -> Unit,
    toggles: List<VtopToggle>,
) {
    var menu by remember { mutableStateOf(false) }
    TopAppBar(
        title = {
            Column {
                Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.testTag("vtop.title"))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Lucide.LockKeyhole, null, Modifier.size(12.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(
                        "vtop.vitap.ac.in",
                        Modifier.padding(start = Space.xs),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                    )
                }
            }
        },
        navigationIcon = { IconAction(onClose, "Close", Modifier.testTag("vtop.close")) { Icon(Lucide.ArrowLeft, "Close") } },
        actions = {
            IconAction(if (enabled) onSearch else null, "Search VTOP pages", Modifier.testTag("vtop.search.open")) { Icon(Lucide.Search, "Search VTOP pages", Modifier.size(20.dp)) }
            IconAction(if (enabled) onHome else null, "VTOP Home", Modifier.testTag("vtop.home")) { Icon(Lucide.House, "VTOP Home", Modifier.size(20.dp)) }
            Box {
                IconAction(if (enabled) ({ menu = true; onMenu() }) else null, "More", Modifier.testTag("vtop.menu")) { Icon(Lucide.EllipsisVertical, "More", Modifier.size(20.dp)) }
                // A popup window: its tags need their own resource-id switch.
                DropdownMenu(menu, { menu = false }, Modifier.semantics { testTagsAsResourceId = true }, shape = MaterialTheme.shapes.large) {
                    DropdownMenuItem(
                        { Text("Reload VTOP from scratch") },
                        { menu = false; onClearSaved() },
                        leadingIcon = { Icon(Lucide.Trash2, null, Modifier.size(20.dp)) },
                        trailingIcon = saved?.let { { Text(it, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) } },
                        modifier = Modifier.testTag("vtop.clear_saved"),
                    )
                    HorizontalDivider(Modifier.padding(vertical = Space.xs))
                    val haptics = rememberHaptics()
                    for (t in toggles) {
                        DropdownMenuItem(
                            { Text(t.label) },
                            { haptics.toggle(!t.on); t.toggle() },
                            trailingIcon = { AppSwitch(t.on, null, Modifier.padding(start = Space.md)) },
                            modifier = Modifier.testTag("vtop.menu.${t.tag}"),
                        )
                    }
                }
            }
        },
        colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
        modifier = Modifier.testTag("vtop.toolbar"),
    )
}
