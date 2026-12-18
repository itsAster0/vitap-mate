package vitapmate

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RotateCw
import com.composables.icons.lucide.SendHorizontal
import com.composables.icons.lucide.TriangleAlert
import kotlinx.coroutines.launch
import vitapmate.core.HapticStyle
import vitapmate.core.HostEffect
import vitapmate.core.Kv
import vitapmate.core.SettingChange
import vitapmate.core.SettingValue
import vitapmate.core.SwitchKey
import vitapmate.core.Tone
import vitapmate.core.UiEvent
import vitapmate.data.AppScope
import vitapmate.data.ScreenStore
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.data.problemOf
import vitapmate.data.SemesterChoice
import vitapmate.data.Settings
import vitapmate.data.rememberScriptScreen
import vitapmate.features.settings.SemesterPickerSheet
import vitapmate.observability.Log
import vitapmate.ui.AppDialog
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.Haptics
import vitapmate.ui.IconCircle
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.LocalNav
import vitapmate.ui.LocalOpenDetail
import vitapmate.ui.Route
import vitapmate.ui.ScriptRenderer
import vitapmate.ui.ScriptSkeleton
import vitapmate.ui.SectionCard
import vitapmate.ui.Space
import vitapmate.ui.ToastTone
import vitapmate.ui.rememberCopy
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberOpenLink
import vitapmate.ui.shortSemesterName
import vitapmate.ui.showToast

// A script says where a link goes, so only to what the student would open from a page.
private val LINK_SCHEMES = listOf("https:", "mailto:", "tel:")

/** The settings a script may change: the ones it can read. */
private val SCRIPT_SWITCHES = mapOf("semester_picker" to SwitchKey.SEMESTER_PICKER, "calculated_insights" to SwitchKey.CALCULATED_INSIGHTS)

/**
 * The screen [screenId] of the script pack, for one [item] when it is a detail. It draws natively
 * ([ScriptRenderer]); one that fails shows [ScriptProblem], over its last good view if it has one.
 */
@Composable
fun ScriptScreen(screenId: String, item: String? = null) {
    val params = remember(item) { listOfNotNull(item?.let { Kv("item", it) }) }
    var proposal by remember { mutableStateOf<HostEffect.ProposeWrite?>(null) }
    val store = rememberScriptScreen(
        screenId,
        params,
        rememberHostEffects(screenId) { write ->
            // One at a time: an older one still open is answered as cancelled.
            proposal?.let { send(UiEvent.EffectDone(it.id, false, null)) }
            proposal = write
        },
    )
    val drawn = store.tree.root != null
    val failed = store.error != null
    Column(Modifier.fillMaxSize().testTag("$screenId.script")) {
        if (failed) ScriptProblem(store, if (drawn) Modifier else Modifier.weight(1f).verticalScroll(rememberScrollState()), compact = drawn)
        when {
            drawn -> ScriptRenderer(store.tree, screenId, store::send, Modifier.weight(1f), store.scroll) { ScriptSemester(screenId) }
            !failed -> ScriptSkeleton()
        }
    }
    proposal?.let { write ->
        ConfirmWrite(write, screenId) { confirmed ->
            proposal = null
            // shortcut: Core has no call that sends a script's VTOP write yet, so a confirmed one is answered as not sent and
            // nothing shows as done before VTOP says so; call it here, and answer when VTOP has, once Rust exports one.
            if (confirmed) showToast("Couldn't send this", "This version of the app can't send it yet.", tone = ToastTone.Warning)
            store.send(UiEvent.EffectDone(write.id, false, if (confirmed) "This version of the app can't send it yet." else null))
        }
    }
}

/** What a script would send to VTOP, as the student checks it before it goes: [onDone] with whether they confirmed. */
@Composable
private fun ConfirmWrite(write: HostEffect.ProposeWrite, screenId: String, onDone: (Boolean) -> Unit) {
    AppDialog(
        onDismiss = { onDone(false) },
        title = write.title,
        confirm = "Send",
        onConfirm = { onDone(true) },
        icon = Lucide.SendHorizontal,
        confirmTag = "$screenId.write.confirm",
        dismissTag = "$screenId.write.dismiss",
    ) {
        Column(Modifier.fillMaxWidth().testTag("$screenId.write"), verticalArrangement = Arrangement.spacedBy(Space.sm)) {
            write.summary.forEach { WriteRow(it, emphasized = true) }
            write.fields.forEach { WriteRow(it, emphasized = false) }
        }
    }
}

@Composable
private fun WriteRow(row: Kv, emphasized: Boolean) {
    Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, Arrangement.spacedBy(Space.md)) {
        Text(row.key, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(
            row.value,
            Modifier.weight(1.4f),
            style = if (emphasized) MaterialTheme.typography.bodyLarge else MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface,
            textAlign = TextAlign.End,
        )
    }
}

/** Does what a script asks of the app. Nothing here changes anything on VTOP; a proposed write goes to [onPropose] to be confirmed. */
@Composable
private fun rememberHostEffects(screenId: String, onPropose: ScreenStore.(HostEffect.ProposeWrite) -> Unit): ScreenStore.(HostEffect) -> Unit {
    val copy = rememberCopy()
    val openLink = rememberOpenLink()
    val haptics = rememberHaptics()
    val nav = LocalNav.current
    val detail = LocalOpenDetail.current
    val src = "ui.$screenId"
    return { effect ->
        when (effect) {
            is HostEffect.Toast -> showToast(effect.title, effect.message, tone = effect.tone.toast())
            is HostEffect.Copy -> copy(effect.text)
            is HostEffect.OpenUrl ->
                if (LINK_SCHEMES.any { effect.url.startsWith(it, ignoreCase = true) }) openLink(effect.url) else Log.warn(src, "link refused: not https, mailto or tel")
            is HostEffect.OpenRoute -> nav.push(Route.parse(effect.route))
            is HostEffect.OpenDetail -> detail.open(effect.screen, effect.item, effect.title)
            is HostEffect.Haptic -> haptics.play(effect.style)
            is HostEffect.SetSetting -> {
                val key = SCRIPT_SWITCHES[effect.key]
                val value = effect.value
                if (key != null && value is SettingValue.Bool) Settings.set(SettingChange.Switch(key, value.on)) else Log.warn(src, "setting refused: ${effect.key}")
            }
            // Rust refreshes and follows pages itself; one that still gets here is refreshed as a pull would.
            is HostEffect.RefreshPage -> send(UiEvent.Refresh)
            is HostEffect.WatchPage, is HostEffect.UnwatchPage -> Log.debug(src, "page follow left to Rust: ${effect::class.simpleName}")
            is HostEffect.ProposeWrite -> onPropose(effect)
            is HostEffect.DownloadFile -> download(effect, src)
        }
    }
}

/** Saves the file to Docs, off the main thread and past the screen, and tells the script how it went. */
private fun ScreenStore.download(effect: HostEffect.DownloadFile, src: String) {
    AppScope.launch {
        attempt { coreFlow("$screenId.download") { core, flow -> core.downloadScriptFile(flow, effect.path, effect.name) } }
            .onSuccess {
                showToast("Saved to Docs", effect.name, tone = ToastTone.Success)
                send(UiEvent.EffectDone(effect.id, true, null))
            }
            .onFailure {
                val problem = problemOf(it, src)
                showToast(problem)
                send(UiEvent.EffectDone(effect.id, false, problem.message))
            }
    }
}

private fun Tone.toast(): ToastTone = when (this) {
    Tone.SUCCESS -> ToastTone.Success
    Tone.WARNING -> ToastTone.Warning
    Tone.DANGER -> ToastTone.Error
    Tone.NEUTRAL, Tone.ACCENT, Tone.LAB -> ToastTone.Neutral
}

private fun Haptics.play(style: HapticStyle) = when (style) {
    HapticStyle.TICK -> tick()
    HapticStyle.CONFIRM -> confirm()
    HapticStyle.REJECT -> reject()
    HapticStyle.THRESHOLD -> threshold()
    HapticStyle.LONG_PRESS -> longPress()
    HapticStyle.OPEN -> open()
}

/**
 * The semester a scripted screen shows. Scripts know only the student's own semester, so unlike
 * `SemesterPicker` a pick here is for the whole app, and it opens the sheet that says so.
 */
@Composable
private fun ScriptSemester(screenId: String) {
    if (!Settings.current.semesterPicker) return
    val shown = SemesterChoice.semesters?.items?.firstOrNull { it.id == SemesterChoice.selected } ?: return
    var open by remember { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val color = MaterialTheme.colorScheme.onSurfaceVariant
    Row(
        Modifier.padding(horizontal = Space.sm).clip(MaterialTheme.shapes.small)
            .clickable(onClickLabel = "Choose semester") { haptics.tick(); open = true }
            .padding(horizontal = Space.sm, vertical = 6.dp)
            .testTag("$screenId.semester"),
        Arrangement.spacedBy(Space.xs),
        Alignment.CenterVertically,
    ) {
        Text(listOf(shortSemesterName(shown), shown.note).filter { it.isNotBlank() }.joinToString(" "), style = MaterialTheme.typography.titleMedium, color = color, maxLines = 1)
        Icon(Lucide.ChevronDown, null, Modifier.size(18.dp), tint = color)
    }
    if (open) SemesterPickerSheet { open = false }
}

/** A scripted screen that failed. [compact] above what it last drew, else in place of it. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ScriptProblem(store: ScreenStore, modifier: Modifier, compact: Boolean) {
    val error = store.error ?: return
    val retry = @Composable { fill: Modifier -> Button(store::reload, fill.testTag("${store.screenId}.retry"), prefix = Lucide.RotateCw) { Text("Try again") } }
    val reset = @Composable { fill: Modifier ->
        Button(store::enterSafeMode, fill.testTag("${store.screenId}.reset"), ButtonVariant.Tonal) { Text("Use the original", maxLines = 1) }
    }
    Column(
        modifier.fillMaxWidth().padding(start = Space.sm, top = Space.xs, end = Space.sm, bottom = if (compact) Space.sm else LocalContentPadding.current.calculateBottomPadding() + Space.lg),
        if (compact) Arrangement.Top else Arrangement.Center,
    ) {
        SectionCard(Modifier.fillMaxWidth().testTag("${store.screenId}.problem").semantics { liveRegion = LiveRegionMode.Polite }) {
            if (compact) {
                Text(error.message, style = MaterialTheme.typography.titleMediumEmphasized)
                Row(Modifier.padding(top = Space.md), Arrangement.spacedBy(Space.sm)) {
                    retry(Modifier.weight(1f))
                    reset(Modifier.weight(1f))
                }
            } else {
                Column(Modifier.fillMaxWidth().padding(vertical = Space.md), Arrangement.spacedBy(Space.sm), Alignment.CenterHorizontally) {
                    IconCircle(Lucide.TriangleAlert, AppTheme.tones.warning, 72.dp)
                    Text(error.message, Modifier.padding(top = Space.sm), style = MaterialTheme.typography.headlineSmallEmphasized, textAlign = TextAlign.Center)
                    Text(
                        "Your data is safe. Try again, or go back to the screen this version of the app came with.",
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(Space.sm))
                    retry(Modifier.fillMaxWidth())
                    reset(Modifier.fillMaxWidth())
                }
            }
        }
    }
}
