package vitapmate.data

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.Doc
import vitapmate.core.MealWindow
import vitapmate.core.MessTable
import vitapmate.core.MessToday
import vitapmate.core.SettingChange
import vitapmate.core.decodeMealWindows

// Spreadsheet zip/XML decoding stays in Kotlin (`Spreadsheet.kt`); parsing, dates, dishes and
// meal windows are Rust's (`rust/vmate-core/src/mess_menu.rs`).

fun messTables(doc: Doc): List<MessTable> = Docs.withFile(doc, ::readSpreadsheet).map { (name, rows) -> MessTable(name, rows) }

fun messTables(file: java.io.File): List<MessTable>? = attempt { readSpreadsheet(file) }.getOrNull()?.map { (name, rows) -> MessTable(name, rows) }

/**
 * Rust's mess menu at [atMs]. A spreadsheet picked before Rust kept its sheets is read here once
 * (or stops being the menu when it no longer reads).
 */
suspend fun messToday(core: Core, flow: String, atMs: Long): MessToday {
    val today = core.messToday(flow, atMs)
    if (today !is MessToday.Unread) return today
    val tables = withContext(Dispatchers.IO) { attempt { messTables(today.doc) }.getOrNull() }
    if (tables == null) Docs.setMessMenu(today.doc.id, false) else Docs.useAsMessMenu(today.doc.id, tables, null)
    return withContext(Dispatchers.IO) { core.messToday(flow, atMs) }
}

object MessTimings {
    var windows: List<MealWindow>
        get() = Settings.current.messWindows()
        set(value) = Settings.set(SettingChange.MessTimings(value))

    var sheet: String?
        get() = Settings.current.messSheet
        set(value) = Settings.set(SettingChange.MessSheet(value))

    fun reset() = Settings.set(SettingChange.MessTimings(null))

    /** Migrates legacy SharedPreferences mess timings into Rust's settings once. */
    fun load(context: Context) {
        Settings.load(context)
        val p = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
        p.getString("settings_mess_timings", null)?.let { windows = decodeMealWindows(it) }
        p.getString("mess_menu_sheet", null)?.let { sheet = it }
        p.edit { remove("settings_mess_timings").remove("mess_menu_sheet") }
    }
}
