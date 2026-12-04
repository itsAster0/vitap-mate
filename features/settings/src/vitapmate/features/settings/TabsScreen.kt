package vitapmate.features.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Plus
import vitapmate.ui.AppTheme
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.ArrowDown
import com.composables.icons.lucide.ArrowUp
import com.composables.icons.lucide.CircleMinus
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import vitapmate.core.SettingChange
import vitapmate.core.defaultSettings
import vitapmate.core.navTabsAdd
import vitapmate.core.navTabsMax
import vitapmate.data.Settings
import vitapmate.observability.Log
import vitapmate.ui.GroupItem
import vitapmate.ui.ListGroup
import vitapmate.ui.MORE
import vitapmate.ui.Page

/** Settings → Tabs in the bar: pick up to 5 and order them (Rust's rules apply). */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun TabsScreen() {
    val env = LocalSettingsEnv.current
    val tabs = env.navTabs()
    val max = navTabsMax().toInt()
    val full = tabs.size >= max
    fun save(next: List<String>) {
        Settings.set(SettingChange.NavTabs(next))
        Log.info("ui.settings", "tabs ${Settings.current.navTabs.joinToString(",")}")
    }
    Page("Tabs in the bar", "settings.tabs", actions = {
        TextButton({ save(defaultSettings().navTabs) }, Modifier.testTag("settings.tabs.reset")) { Text("Reset") }
    }) { padding ->
        LazyColumn(contentPadding = padding) {
            item("preview") {
                Column(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).background(AppTheme.colors.card, MaterialTheme.shapes.extraLarge).padding(16.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text("Preview", Modifier.fillMaxWidth(), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    BarPreview(iconSize = 22.dp, gap = 22.dp)
                }
            }
            item {
                ListGroup("In the bar (${tabs.size} of $max)", footer = "More always stays: it holds everything else.") {
                    tabs.forEachIndexed { i, id ->
                        val f = env.featureById(id) ?: return@forEachIndexed
                        GroupItem(f.label, "settings.tab.$id", f.icon, trailing = {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                // Up and down as one joined pair.
                                Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                                    FilledTonalIconButton(
                                        { save(tabs.toMutableList().apply { add(i - 1, removeAt(i)) }) },
                                        Modifier.size(40.dp).testTag("settings.tab.$id.up"),
                                        enabled = i > 0,
                                        shape = RoundedCornerShape(topStart = 20.dp, bottomStart = 20.dp, topEnd = 6.dp, bottomEnd = 6.dp),
                                    ) {
                                        Icon(Lucide.ArrowUp, "Move ${f.label} up", Modifier.size(20.dp))
                                    }
                                    FilledTonalIconButton(
                                        { save(tabs.toMutableList().apply { add(i + 1, removeAt(i)) }) },
                                        Modifier.size(40.dp).testTag("settings.tab.$id.down"),
                                        enabled = i < tabs.lastIndex,
                                        shape = RoundedCornerShape(topStart = 6.dp, bottomStart = 6.dp, topEnd = 20.dp, bottomEnd = 20.dp),
                                    ) {
                                        Icon(Lucide.ArrowDown, "Move ${f.label} down", Modifier.size(20.dp))
                                    }
                                }
                                if (id == MORE) {
                                    IconButton({}, Modifier.testTag("settings.tab.$id.locked"), enabled = false) { Icon(Lucide.Lock, "More can't be removed") }
                                } else {
                                    IconButton(
                                        { save(tabs - id) },
                                        Modifier.testTag("settings.tab.$id.remove"),
                                        colors = IconButtonDefaults.iconButtonColors(contentColor = AppTheme.tones.danger.base),
                                    ) { Icon(Lucide.CircleMinus, "Remove ${f.label}") }
                                }
                            }
                        })
                    }
                }
            }
            item {
                ListGroup("Not in the bar", Modifier.padding(top = 8.dp), footer = if (full) "The bar is full; remove a tab to add another." else null) {
                    env.tabChoices.filter { it.id !in tabs && env.featureAvailable(it) }.forEach { f ->
                        GroupItem(f.label, "settings.add.${f.id}", f.icon, if (f.id == env.messOrExamsId) "Exams from an hour before a paper until 20 min into it, else the mess menu, named for the meal on now" else null, enabled = !full, trailing = {
                            FilledTonalButton(onClick = { save(navTabsAdd(tabs, f.id)) }, modifier = Modifier.testTag("settings.add.${f.id}.add"), enabled = !full, shapes = ButtonDefaults.shapes()) {
                                Icon(Lucide.Plus, "Add ${f.label}", Modifier.size(18.dp))
                                Spacer(Modifier.size(6.dp))
                                Text("Add")
                            }
                        })
                    }
                }
            }
        }
    }
}

/** A small copy of the bar: the icons of the tabs in it, in order (Appearance's row, this page's preview). */
@Composable
fun BarPreview(modifier: Modifier = Modifier, iconSize: Dp = 15.dp, gap: Dp = 12.dp) {
    val env = LocalSettingsEnv.current
    Row(
        modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh, RoundedCornerShape(iconSize - 1.dp)).padding(horizontal = iconSize * 2 / 3, vertical = iconSize / 3),
        horizontalArrangement = Arrangement.spacedBy(gap),
    ) {
        env.navTabs().forEach { id -> env.featureById(id)?.let { Icon(it.icon, null, Modifier.size(iconSize), tint = MaterialTheme.colorScheme.onSurface) } }
    }
}
