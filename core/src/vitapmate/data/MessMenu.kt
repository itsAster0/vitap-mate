package vitapmate.data

import android.content.Context
import androidx.core.content.edit
import vitapmate.core.Doc
import vitapmate.core.MealWindow
import vitapmate.core.MessMenu
import vitapmate.core.MessTable
import vitapmate.core.SettingChange
import vitapmate.core.decodeMealWindows
import vitapmate.core.readMessMenu

// Spreadsheet zip/XML decoding stays in Kotlin (`Spreadsheet.kt`); parsing, dates, dishes and
// meal windows are Rust's (`rust/vtop-ffi/src/mess_menu.rs`).

/** [doc]'s sheets, decoded for Rust (name and rows of cell text, in workbook order). Disk: off the main thread. */
fun messTables(doc: Doc): List<MessTable> = Docs.withFile(doc, ::readSpreadsheet).map { (name, rows) -> MessTable(name, rows) }

/** [doc] read as the mess menu, its year the one nearest to [nowYear]/[nowMonth]; throws `MessMenuException.Format` when it isn't one. */
fun readMessMenu(doc: Doc, nowYear: Int, nowMonth: Int): MessMenu = readMessMenu(messTables(doc), doc.name, nowYear, nowMonth)

/** Settings → Mess Timings and the menu's picked sheet, kept in Rust's settings; Compose state through [Settings]. */
object MessTimings {
    /** Breakfast to dinner (index by `Meal.ordinal`). */
    var windows: List<MealWindow>
        get() = Settings.current.messWindows()
        set(value) = Settings.set(SettingChange.MessTimings(value))

    /** The sheet picked in Docs ("Special"); null for the first. */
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
