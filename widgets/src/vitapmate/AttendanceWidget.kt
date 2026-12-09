package vitapmate

import android.content.Context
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
import kotlin.math.roundToInt
import vitapmate.core.ClassKind
import vitapmate.data.Settings
import vitapmate.observability.Log

object AttendanceWidget : GlanceAppWidget() {
    private class Line(val percent: String, val name: String, val isLab: Boolean, val code: String, val advice: String, val safe: Boolean) {
        val kind: String get() = if (isLab) "Lab" else "Theory"
    }

    override val sizeMode = SizeMode.Exact

    override val previewSizeMode = SizeMode.Responsive(setOf(DpSize(250.dp, 180.dp)))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        Widgets.loadSettings(context)
        val lines = load(context)
        provideContent { WidgetTheme { Widget(lines) } }
    }

    override suspend fun providePreview(context: Context, widgetCategory: Int) {
        Widgets.loadSettings(context)
        val lines = listOf(
            Line("71%", "Operating Systems", false, "CSE3003", "Attend 3", false),
            Line("78%", "Computer Networks", true, "CSE3001", "Don't skip", true),
            Line("84%", "Data Structures", false, "CSE2001", "Can skip 4", true),
        )
        provideContent { WidgetTheme { Widget(lines) } }
    }

    private suspend fun load(context: Context): List<Line>? = Widgets.cached(context, "attendance") { c, f ->
        val courses = c.cachedAttendance(f)?.courses ?: return@cached null
        val insights = Settings.current.calculatedInsights
        val skips = Settings.current.effectiveSkipAdvice()
        val ordered = if (insights) {
            // Debarred, then below 75% by the classes to attend, then by the classes to spare; courses with none held last.
            courses.sortedWith(compareBy({ it.total == 0 }, { !it.debarred }, { it.safe }, { it.canSkip - it.mustAttend }, { it.percent }))
        } else {
            courses
        }
        Log.info("widget", "attendance", f, mapOf("courses" to "${courses.size}", "insights" to "$insights"))
        ordered.map {
            val percent = if (insights) {
                if (it.total == 0) "–" else "${it.percent.roundToInt()}%"
            } else {
                it.reportedPercent?.let { p -> "${p.roundToInt()}%" } ?: "–"
            }
            val label = when {
                it.debarred -> "Debarred"
                !insights -> if (it.total == 0) "No classes yet" else "${it.attended}/${it.total}"
                it.total == 0 -> "No classes yet"
                !it.safe || skips -> it.advice
                else -> "${it.sessionsAttended}/${it.sessionsHeld}"
            }
            Line(percent, it.name, it.kind == ClassKind.LAB, it.code, label, if (insights) it.safe else !it.debarred)
        }
    }

    @Composable
    private fun Widget(lines: List<Line>?) {
        val top = lines?.firstOrNull()
        if (top == null) {
            WidgetMessage("attendance", "widget_user_check", if (lines == null) "Open Vitap Mate to load your attendance" else "No attendance yet")
            return
        }
        if (!widgetTall()) {
            WidgetShort("attendance", top.advice, top.name, { BadgeText(top.percent, top.kind, !top.safe) }, !top.safe)
            return
        }
        val c = GlanceTheme.colors
        WidgetTall("attendance", top.percent, top.advice, top.name, { Chips("", listOf(top.code, top.kind), 12.sp) }, if (lines.size > 1) "Attendance" else "", !top.safe) { open ->
            val rows = lines.drop(1)
            itemsIndexed(rows) { i, l ->
                val tone = if (l.safe) c.onSurfaceVariant else c.error
                WidgetRow(i, rows.size, edge = false, onClick = open) {
                    Text(l.percent, GlanceModifier.width(44.dp), TextStyle(tone, 12.sp, if (l.safe) FontWeight.Medium else FontWeight.Bold), maxLines = 1)
                    Text(
                        if (l.isLab) "${l.name} · Lab" else l.name,
                        GlanceModifier.defaultWeight(),
                        TextStyle(c.onSurface, 13.5.sp, FontWeight.Medium),
                        maxLines = 1,
                    )
                    Text(l.advice, GlanceModifier.padding(start = 10.dp), TextStyle(tone, 12.sp, if (l.safe) FontWeight.Normal else FontWeight.Bold), maxLines = 1)
                }
            }
        }
    }
}

class AttendanceWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = AttendanceWidget
}
