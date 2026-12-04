package vitapmate.data

import android.content.Context
import androidx.core.content.edit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.domain.Doc
import vitapmate.domain.MealWindow
import vitapmate.domain.MessTable
import vitapmate.domain.MessToday
import vitapmate.domain.SettingChange
import vitapmate.domain.decodeMealWindows

// Spreadsheet zip/XML decoding stays in Kotlin (`Spreadsheet.kt`); parsing, dates, dishes and
// meal windows are Rust's (`rust/vtop-ffi/src/mess_menu.rs`).

/** [doc]'s sheets, decoded for Rust (name and rows of cell text, in workbook order). Disk: off the main thread. */
fun messTables(doc: Doc): List<MessTable> = Docs.withFile(doc, ::readSpreadsheet).map { (name, rows) -> MessTable(name, rows) }

/** [file]'s sheets for Rust; null when it has none to read (not an .xlsx: .xls, .ods, a PDF). Disk: off the main thread. */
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

/** Settings → Mess Timings and the menu's picked sheet, kept in Rust's settings; Compose state through [Settings]. */
object MessTimings {
    /** Breakfast to dinner (index by `Meal.ordinal`). */
    var windows: List<MealWindow>
        get() = Settings.current.messWindows()
        set(value) = Settings.set(SettingChange.MessTimings(value))

    /** The mess picked ("Special"); null for the first sheet. */
    var sheet: String?
        get() = Settings.current.messSheet
        set(value) = Settings.set(SettingChange.MessSheet(value))

    fun reset() = Settings.set(SettingChange.MessTimings(null))

    /** Moves the values older versions kept in SharedPreferences (the Flutter keys) into Rust's settings, once. */
    fun load(context: Context) {
        Settings.load(context)
        val p = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
        p.getString("settings_mess_timings", null)?.let { windows = decodeMealWindows(it) }
        p.getString("mess_menu_sheet", null)?.let { sheet = it }
        p.edit { remove("settings_mess_timings").remove("mess_menu_sheet") }
    }
}
