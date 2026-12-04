package vitapmate

import android.content.Context
import android.text.format.DateFormat
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.*
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.provideContent
import androidx.glance.layout.padding
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import vitapmate.domain.Meal
import vitapmate.domain.MealWindow
import vitapmate.domain.MessPhase
import vitapmate.domain.MessSource
import vitapmate.domain.MessToday
import vitapmate.data.MessTimings
import vitapmate.data.clockMs
import vitapmate.data.messToday
import vitapmate.features.docs.messFeature
import vitapmate.features.docs.monthName
import vitapmate.observability.Log
import vitapmate.ui.clock
import vitapmate.ui.formatDay

/**
 * Home-screen widget from the mess menu in use (on the mess picked) and the mess timings: the meal
 * on now or next, and at 2+ rows high that day's meals (tomorrow's after dinner). Without a menu,
 * or once its month is over, a line that opens the Mess screen. Flow `widget.mess`; see [Widgets].
 */
object MessWidget : GlanceAppWidget() {
    /** One meal as drawn: its serving hours and what's on ("Idli, Sambar, Chutney"). */
    private class Line(val meal: Meal, val window: MealWindow, val items: String)

    /** The day's meals, [next] on now ([started]) or next; [tomorrow] once today's are over. */
    private class Menu(val meals: List<Line>, val next: Meal, val started: Boolean, val tomorrow: Boolean)

    override val sizeMode = SizeMode.Exact

    override val previewSizeMode = SizeMode.Responsive(setOf(DpSize(250.dp, 180.dp)))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val menu = load(context)
        val h24 = DateFormat.is24HourFormat(context)
        provideContent { GlanceTheme { Widget(menu, h24) } }
    }

    override suspend fun providePreview(context: Context, widgetCategory: Int) {
        val items = mapOf(Meal.BREAKFAST to "Idli, Sambar, Coconut Chutney", Meal.LUNCH to "Jeera Rice, Dal Tadka, Paneer Butter Masala", Meal.SNACKS to "Samosa, Tea", Meal.DINNER to "Chapati, Veg Kurma, Curd Rice")
        val lines = Meal.entries.map { Line(it, MessTimings.windows[it.ordinal], items.getValue(it)) }
        provideContent { GlanceTheme { Widget(Result.success(Menu(lines, Meal.LUNCH, true, false)), h24 = false) } }
    }

    /** Null without a menu; a failure (its message the line to show) when there is no day to draw. */
    private suspend fun load(context: Context): Result<Menu>? = Widgets.cached(context, "mess") { c, f ->
        val set = messToday(c, f, clockMs()) as? MessToday.Set ?: return@cached null
        val table = set.source as? MessSource.Table ?: return@cached Result.failure(IllegalStateException("Tap to see your mess menu"))
        when (val phase = set.phase) {
            is MessPhase.Ended -> return@cached Result.failure(IllegalStateException("${monthName(phase.menuMonth % 12 + 1)} menu missing · Tap to add"))
            is MessPhase.NotStarted -> return@cached Result.failure(IllegalStateException("Mess menu starts on ${formatDay(phase.startsDay, "d MMMM")}"))
            else -> Unit
        }
        val at = c.now(f, clockMs())
        val now = at.meal
        val day = now.day
        val menu = table.menu
        val sheet = menu.sheets[table.sheet.toInt().coerceIn(0, menu.sheets.lastIndex)]
        // Tomorrow's breakfast may fall in the next month, which this menu doesn't list.
        val dom = formatDay(day, "d").toInt().takeIf { menu.month == null || menu.month == formatDay(day, "M").toInt() }
        Log.info("widget", "mess", f, mapOf("sheets" to "${menu.sheets.size}", "in_month" to "${dom != null}", "meal" to "${now.meal}"))
        val lines = Meal.entries.map { m -> Line(m, now.windows[m.ordinal], dom?.let { sheet.itemsFor(it, m) }.orEmpty().joinToString(", ") { it.name }) }
        Result.success(Menu(lines, now.meal, now.started, day != at.today))
    }

    @Composable
    private fun Widget(result: Result<Menu>?, h24: Boolean) {
        val menu = result?.getOrNull()
        if (menu == null) {
            val text = result?.exceptionOrNull()?.message ?: "Add your mess menu · Tap to add"
            WidgetMessage(messFeature.id, R.drawable.widget_utensils, text)
            return
        }
        val next = menu.meals.first { it.meal == menu.next }
        val now = menu.started
        val label = if (menu.tomorrow) "Tomorrow" else if (now) "Now" else "Next"
        val range = "${clock(next.window.start, h24)} – ${clock(next.window.end, h24)}"
        val items = next.items.ifEmpty { "Not on the menu" }
        if (!widgetTall()) {
            val (time, half) = clock(next.window.start, h24).split(" ").let { it[0] to it.getOrNull(1) }
            WidgetShort(messFeature.id, "${next.meal.label()} · $label", items, { BadgeText(time, half) }) {
                Chips("", listOfNotNull(if (now) "ends ${clock(next.window.end, h24)}" else null), 11.5.sp)
            }
            return
        }
        val c = GlanceTheme.colors
        val whatsOn: @Composable () -> Unit = { Text(items, GlanceModifier.padding(top = 3.dp), TextStyle(c.onPrimary, 13.sp), maxLines = 2) }
        WidgetTall(messFeature.id, label, range, next.meal.label(), whatsOn, if (menu.tomorrow) "Tomorrow" else "Today") {
            menu.meals.forEachIndexed { i, l ->
                val cur = l.meal == menu.next
                val past = !menu.tomorrow && l.meal.ordinal < menu.next.ordinal
                WidgetRow(i, menu.meals.size, cur) {
                    // Meals already over drawn fainter, the one on now or next bold.
                    val muted = if (past) c.outline else c.onSurfaceVariant
                    Text(clock(l.window.start, h24), GlanceModifier.width(66.dp), TextStyle(if (cur) c.primary else muted, 12.sp, if (cur) FontWeight.Bold else FontWeight.Medium), maxLines = 1)
                    Text(l.meal.label(), GlanceModifier.width(72.dp), TextStyle(if (past) c.outline else c.onSurface, 13.5.sp, if (cur) FontWeight.Bold else FontWeight.Medium), maxLines = 1)
                    Text(l.items, GlanceModifier.defaultWeight(), TextStyle(muted, 12.sp), maxLines = 1)
                }
            }
        }
    }
}

/** Registered in the app's manifest with res/xml/mess_widget.xml. */
class MessWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = MessWidget
}
