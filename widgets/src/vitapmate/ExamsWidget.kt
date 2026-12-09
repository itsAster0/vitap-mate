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
import androidx.glance.appwidget.lazy.itemsIndexed
import androidx.glance.appwidget.provideContent
import androidx.glance.layout.padding
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import vitapmate.data.clockMs
import vitapmate.data.istDay
import vitapmate.observability.Log
import vitapmate.ui.clock
import vitapmate.ui.formatDay

object ExamsWidget : GlanceAppWidget() {
    private class Paper(val exam: String, val name: String, val day: Int, val time: String, val venue: String, val seat: String)

    private class Schedule(val today: Int, val papers: List<Paper>)

    override val sizeMode = SizeMode.Exact

    override val previewSizeMode = SizeMode.Responsive(setOf(DpSize(250.dp, 180.dp)))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        Widgets.loadSettings(context)
        val schedule = load(context, DateFormat.is24HourFormat(context))
        provideContent { WidgetTheme { Widget(schedule) } }
    }

    override suspend fun providePreview(context: Context, widgetCategory: Int) {
        Widgets.loadSettings(context)
        val today = istDay(System.currentTimeMillis())
        val papers = listOf(
            Paper("CAT-II", "Operating Systems", today + 4, "9:30 AM", "AB1 204", "R6 · C6"),
            Paper("CAT-II", "Computer Networks", today + 5, "2:00 PM", "CB 312", ""),
            Paper("CAT-II", "Data Structures", today + 7, "9:30 AM", "AB2 107", ""),
        )
        provideContent { WidgetTheme { Widget(Schedule(today, papers)) } }
    }

    private suspend fun load(context: Context, h24: Boolean): Schedule? = Widgets.cached(context, "exams") { c, f ->
        val now = c.now(f, clockMs())
        val papers = now.papersAhead?.map { (exam, p, day) ->
            val seat = p.seat ?: p.seatNo?.let { "Seat $it" }
            Paper(exam, p.name, day, p.start?.let { clock(it, h24) } ?: p.session.orEmpty(), p.venue.orEmpty(), seat.orEmpty())
        } ?: return@cached null
        Log.info("widget", "exams", f, mapOf("coming" to "${papers.size}", "next_in_days" to "${papers.firstOrNull()?.let { it.day - now.today }}"))
        Schedule(now.today, papers)
    }

    private fun countdown(days: Int) = when (days) {
        0 -> "today"
        1 -> "tomorrow"
        else -> "in $days days"
    }

    @Composable
    private fun Widget(schedule: Schedule?) {
        val next = schedule?.papers?.firstOrNull()
        if (next == null) {
            WidgetMessage("exams", "widget_calendar", if (schedule == null) "Open Vitap Mate to load your exams" else "No exams coming up")
            return
        }
        val inDays = countdown(next.day - schedule.today)
        if (!widgetTall()) {
            val label = listOf("${next.exam} $inDays", next.time).filter { it.isNotEmpty() }.joinToString(" · ")
            WidgetShort("exams", label, next.name, { BadgeText(formatDay(next.day, "d"), formatDay(next.day, "MMM")) }) {
                Chips(next.venue, listOf(next.seat).filter { it.isNotEmpty() }, 11.5.sp)
            }
            return
        }
        val c = GlanceTheme.colors
        val range = "$inDays · ${formatDay(next.day, "EEE d MMM")}"
        WidgetTall("exams", next.exam, range, next.name, { Chips(next.venue, listOf(next.time, next.seat).filter { it.isNotEmpty() }, 12.sp) }, if (schedule.papers.size > 1) "Coming up" else "") { open ->
            val rows = schedule.papers.drop(1)
            itemsIndexed(rows) { i, p ->
                WidgetRow(i, rows.size, edge = false, onClick = open) {
                    Text(formatDay(p.day, "EEE d"), GlanceModifier.width(66.dp), TextStyle(c.onSurfaceVariant, 12.sp, FontWeight.Medium), maxLines = 1)
                    Text(p.name, GlanceModifier.defaultWeight(), TextStyle(c.onSurface, 13.5.sp, FontWeight.Medium), maxLines = 1)
                    if (p.time.isNotEmpty()) Text(p.time, GlanceModifier.padding(start = 10.dp), TextStyle(c.onSurfaceVariant, 12.sp), maxLines = 1)
                }
            }
        }
    }
}

class ExamsWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = ExamsWidget
}
