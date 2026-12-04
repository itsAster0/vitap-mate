package vitapmate

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.BellRing
import com.composables.icons.lucide.Bug
import com.composables.icons.lucide.CalendarCheck
import com.composables.icons.lucide.CalendarMinus
import com.composables.icons.lucide.CalendarRange
import com.composables.icons.lucide.CalendarX
import com.composables.icons.lucide.CircleMinus
import com.composables.icons.lucide.CircleUser
import com.composables.icons.lucide.ClipboardList
import com.composables.icons.lucide.Cookie
import com.composables.icons.lucide.Database
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.FlaskConical
import com.composables.icons.lucide.History
import com.composables.icons.lucide.KeySquare
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Palette
import com.composables.icons.lucide.Radio
import com.composables.icons.lucide.RefreshCcw
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.RotateCw
import com.composables.icons.lucide.Scan
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.Trash
import com.composables.icons.lucide.Unplug
import com.composables.icons.lucide.Utensils
import com.composables.icons.lucide.Wrench
import com.composables.icons.lucide.Zap
import kotlinx.coroutines.delay
import vitapmate.domain.CustomRow
import vitapmate.domain.RowTone
import vitapmate.domain.SettingAction
import vitapmate.domain.SettingChange
import vitapmate.domain.SettingConfirm
import vitapmate.domain.SettingIcon
import vitapmate.domain.SettingRow
import vitapmate.domain.SwitchKey
import vitapmate.data.Settings
import vitapmate.observability.Log
import vitapmate.ui.AppDialog
import vitapmate.ui.AppTheme
import vitapmate.ui.StatusChip
import vitapmate.ui.Tone
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.rememberHaptics

/** Rust's settings rows cut into groups: each starts at a Section or a Block. */
fun List<SettingRow>.groups(): List<List<SettingRow>> = fold(mutableListOf<MutableList<SettingRow>>()) { groups, row ->
    if (groups.isEmpty() || row is SettingRow.Section || row is SettingRow.Block) groups.add(mutableListOf(row)) else groups.last().add(row)
    groups
}

/** A confirmation waiting to be accepted; [tag] is its row's. */
private class Pending(val confirm: SettingConfirm, val tag: String, val run: () -> Unit)

/**
 * One group of Rust's rows ([groups]) with the look of [ListGroup] and [GroupItem]: [custom] draws
 * Custom and Block rows, a switch saves to [Settings] and then runs [onSwitch] (the platform's
 * side effects), an Action runs [onAction] once confirmed, a Link pushes its screen, a Number
 * edits in a dialog, a Page opens that settings page.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SettingsGroup(
    group: List<SettingRow>,
    custom: @Composable (CustomRow) -> Unit,
    onSwitch: (SwitchKey, Boolean) -> Unit = { _, _ -> },
    onAction: (SettingAction) -> Unit = {},
) {
    val nav = LocalNav.current
    val haptics = rememberHaptics()
    var pending by remember { mutableStateOf<Pending?>(null) }
    var editing by remember { mutableStateOf<SettingRow.Number?>(null) }
    fun save(key: SwitchKey, on: Boolean) {
        Settings.set(SettingChange.Switch(key, on))
        haptics.toggle(on)
        Log.info("ui.settings", "switch", fields = mapOf("key" to key.name.lowercase(), "on" to "$on"))
        onSwitch(key, on)
    }
    fun ask(confirm: SettingConfirm?, tag: String, run: () -> Unit) {
        if (confirm != null) pending = Pending(confirm, tag, run) else run()
    }

    @Composable
    fun Item(row: SettingRow) {
        when (row) {
            is SettingRow.Section, is SettingRow.Block -> Unit
            is SettingRow.Custom -> custom(row.id)
            is SettingRow.Switch -> {
                val i = row.item
                val toggle = { on: Boolean -> if (on) ask(row.confirm, i.tag) { save(row.key, true) } else save(row.key, false) }
                GroupItem(
                    i.label, i.tag, i.icon?.vector, i.detail,
                    enabled = row.enabled,
                    onClick = if (row.enabled) ({ toggle(!row.on) }) else null,
                    trailing = { ItemSwitch(row.on, toggle, enabled = row.enabled) },
                    on = row.on,
                    tone = i.tone?.tone,
                )
            }
            is SettingRow.Link -> GroupItem(
                row.item.label, row.item.tag, row.item.icon?.vector, row.item.detail,
                onClick = { nav.push(Route.Screen(row.to)) },
                trailing = { Chevron() },
                tone = row.item.tone?.tone,
            )
            is SettingRow.Page -> GroupItem(
                row.item.label, row.item.tag, row.item.icon?.vector, row.item.detail,
                onClick = { nav.push(Route.Settings(row.page)) },
                trailing = { Chevron() },
                tone = row.item.tone?.tone,
            )
            is SettingRow.Action -> GroupItem(
                row.item.label, row.item.tag, row.item.icon?.vector, row.item.detail,
                enabled = row.enabled,
                onClick = { ask(row.confirm, row.item.tag) { onAction(row.action) } },
                tone = row.item.tone?.tone,
                iconShape = if (row.helper) MaterialShapes.Cookie7Sided.toShape() else null,
            )
            is SettingRow.Number -> NumberRow(row) { editing = row }
        }
    }

    when (val head = group.first()) {
        is SettingRow.Block -> custom(head.id)
        is SettingRow.Section -> ListGroup(head.title, footer = head.footer, titleEnd = head.note) { group.drop(1).forEach { Item(it) } }
        else -> group.forEach { Item(it) }
    }
    pending?.let { ConfirmDialog(it) { pending = null } }
    editing?.let { n ->
        TextDialog(
            n.item.label,
            n.note,
            "${n.value}",
            number = true,
            check = { it.toIntOrNull()?.let { v -> v in n.min..n.max } == true },
            onDismiss = { editing = null },
            onDefault = { setTunable(n, null) },
        ) { setTunable(n, it.toInt()) }
    }
}

private fun setTunable(n: SettingRow.Number, value: Int?) {
    Settings.set(SettingChange.Tunable(n.key, value))
    Log.info("ui.settings", if (value == null) "tunable default" else "tunable set", fields = mapOf("key" to n.key.name.lowercase()))
}

/** A tunable: its value in a badge in place of an icon, filled with a "Default …" chip when it differs. */
@Composable
private fun NumberRow(row: SettingRow.Number, onClick: () -> Unit) {
    val changed = row.defaultShown != null
    val scheme = MaterialTheme.colorScheme
    GroupItem(
        row.item.label,
        row.item.tag,
        supporting = row.item.detail,
        onClick = onClick,
        lead = {
            Box(
                Modifier.size(64.dp, 40.dp).background(if (changed) scheme.primary else scheme.secondaryContainer, RoundedCornerShape(14.dp)).padding(horizontal = 4.dp),
                Alignment.Center,
            ) {
                Text(row.shown, style = MaterialTheme.typography.labelMedium.nums(), color = if (changed) scheme.onPrimary else scheme.onSecondaryContainer, maxLines = 1)
            }
        },
        below = row.defaultShown?.let { { StatusChip(it, neutralTone, Modifier.padding(top = 6.dp)) } },
    )
}

/** A row's confirmation; Accept counts down its wait first. */
@Composable
private fun ConfirmDialog(p: Pending, onDismiss: () -> Unit) {
    val c = p.confirm
    var left by remember { mutableIntStateOf(c.waitS.toInt()) }
    LaunchedEffect(Unit) {
        while (left > 0) {
            delay(1_000L)
            left--
        }
    }
    AppDialog(
        onDismiss,
        c.title,
        if (left > 0) "${c.accept} ($left)" else c.accept,
        {
            onDismiss()
            p.run()
        },
        icon = c.icon.vector,
        danger = c.danger,
        confirmEnabled = left == 0,
        confirmTag = "${p.tag}.accept",
        dismissTag = "${p.tag}.cancel",
    ) { Text(c.body) }
}

private val RowTone.tone: Tone
    @Composable get() = when (this) {
        RowTone.WARNING -> AppTheme.tones.warning
        RowTone.DANGER -> AppTheme.tones.danger
    }

private val SettingIcon.vector: ImageVector
    get() = when (this) {
        SettingIcon.BELL_RING -> Lucide.BellRing
        SettingIcon.CALENDAR_CHECK -> Lucide.CalendarCheck
        SettingIcon.CALENDAR_MINUS -> Lucide.CalendarMinus
        SettingIcon.CALENDAR_RANGE -> Lucide.CalendarRange
        SettingIcon.CALENDAR_X -> Lucide.CalendarX
        SettingIcon.CIRCLE_MINUS -> Lucide.CircleMinus
        SettingIcon.CIRCLE_USER -> Lucide.CircleUser
        SettingIcon.CLIPBOARD_LIST -> Lucide.ClipboardList
        SettingIcon.COOKIE -> Lucide.Cookie
        SettingIcon.DATABASE -> Lucide.Database
        SettingIcon.DOWNLOAD -> Lucide.Download
        SettingIcon.FLASK_CONICAL -> Lucide.FlaskConical
        SettingIcon.HISTORY -> Lucide.History
        SettingIcon.KEY_SQUARE -> Lucide.KeySquare
        SettingIcon.BUG -> Lucide.Bug
        SettingIcon.PALETTE -> Lucide.Palette
        SettingIcon.RADIO -> Lucide.Radio
        SettingIcon.REFRESH_CCW -> Lucide.RefreshCcw
        SettingIcon.REFRESH_CW -> Lucide.RefreshCw
        SettingIcon.ROTATE_CW -> Lucide.RotateCw
        SettingIcon.SCAN -> Lucide.Scan
        SettingIcon.SPARKLES -> Lucide.Sparkles
        SettingIcon.TRASH -> Lucide.Trash
        SettingIcon.UNPLUG -> Lucide.Unplug
        SettingIcon.UTENSILS -> Lucide.Utensils
        SettingIcon.WRENCH -> Lucide.Wrench
        SettingIcon.ZAP -> Lucide.Zap
    }
