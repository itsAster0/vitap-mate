package vitapmate.themes.holiday

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

// Icons are drawn in black and recoloured by `Icon(tint = ...)`, matching how Lucide vectors are tinted.
private val Ink = SolidColor(Color.Black)

private const val CALENDAR_BODY =
    "M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z"
private val CALENDAR_STROKES = listOf(CALENDAR_BODY, "M8 2v4", "M16 2v4", "M3 10h18")

/** Concave 4-point New Year sparkle centred on ([cx], [cy]); filled so it stays crisp at 21–24dp. */
private fun sparkle(cx: Float, cy: Float, arm: Float): String {
    val k = arm * 0.2f
    return "M$cx ${cy - arm}" +
        "Q${cx + k} ${cy - k} ${cx + arm} $cy" +
        "Q${cx + k} ${cy + k} $cx ${cy + arm}" +
        "Q${cx - k} ${cy + k} ${cx - arm} $cy" +
        "Q${cx - k} ${cy - k} $cx ${cy - arm}Z"
}

private fun festiveIcon(name: String, strokes: List<String>, fills: List<String> = emptyList()): ImageVector =
    ImageVector.Builder(
        name = "Holiday.$name",
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).apply {
        strokes.forEach {
            addPath(
                pathData = addPathNodes(it),
                stroke = Ink,
                strokeLineWidth = 2f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
        fills.forEach { addPath(pathData = addPathNodes(it), fill = Ink) }
    }.build()

/** Calendar crowned with a midnight sparkle where the day grid would sit. */
private val TimetableIcon: ImageVector by lazy {
    festiveIcon("Timetable", CALENDAR_STROKES, listOf(sparkle(12f, 16f, 3.4f)))
}

/** Winter calendar carrying a six-arm snowflake. */
private val CalendarIcon: ImageVector by lazy {
    festiveIcon(
        "Calendar",
        CALENDAR_STROKES + listOf("M12 13v6", "M9.4 14.5l5.2 3", "M14.6 14.5l-5.2 3"),
    )
}

/** Ribbon rosette with a check and a small star caught on its corner. */
private val AttendanceIcon: ImageVector by lazy {
    festiveIcon(
        "Attendance",
        listOf(
            "M18 8a6 6 0 1 1-12 0a6 6 0 1 1 12 0z",
            "M9.5 8l1.75 1.75L14.5 6.5",
            "M15.48 12.89l1.51 8.53a0.5 0.5 0 0 1-0.81 0.47l-3.58-2.69a1 1 0 0 0-1.2 0l-3.59 2.69a0.5 0.5 0 0 1-0.81-0.47l1.51-8.53",
        ),
        listOf(sparkle(20.5f, 3.5f, 2.2f)),
    )
}

/** Three frosted tiles and one outlined New Year sparkle in the corner. */
private val MoreIcon: ImageVector by lazy {
    festiveIcon(
        "More",
        listOf(
            "M4 3h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z",
            "M4 14h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1z",
            "M15 14h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-5a1 1 0 0 1-1-1v-5a1 1 0 0 1 1-1z",
            sparkle(17.5f, 6.5f, 4f),
        ),
    )
}

/** Gear whose hub is a gold star instead of a plain ring. */
private val SettingsIcon: ImageVector by lazy {
    festiveIcon(
        "Settings",
        listOf(
            "M12.22 2h-0.44a2 2 0 0 0-2 2v0.18a2 2 0 0 1-1 1.73l-0.43 0.25a2 2 0 0 1-2 0l-0.15-0.08" +
                "a2 2 0 0 0-2.73 0.73l-0.22 0.38a2 2 0 0 0 0.73 2.73l0.15 0.1a2 2 0 0 1 1 1.72v0.51" +
                "a2 2 0 0 1-1 1.74l-0.15 0.09a2 2 0 0 0-0.73 2.73l0.22 0.38a2 2 0 0 0 2.73 0.73l0.15-0.08" +
                "a2 2 0 0 1 2 0l0.43 0.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h0.44a2 2 0 0 0 2-2v-0.18" +
                "a2 2 0 0 1 1-1.73l0.43-0.25a2 2 0 0 1 2 0l0.15 0.08a2 2 0 0 0 2.73-0.73l0.22-0.39" +
                "a2 2 0 0 0-0.73-2.73l-0.15-0.08a2 2 0 0 1-1-1.74v-0.5a2 2 0 0 1 1-1.74l0.15-0.09" +
                "a2 2 0 0 0 0.73-2.73l-0.22-0.38a2 2 0 0 0-2.73-0.73l-0.15 0.08a2 2 0 0 1-2 0l-0.43-0.25" +
                "a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z",
        ),
        listOf(sparkle(12f, 12f, 3.6f)),
    )
}

/** Rolled scroll sealed with a sparkle. */
private val ExamsIcon: ImageVector by lazy {
    festiveIcon(
        "Exams",
        listOf(
            "M19 17V5a2 2 0 0 0-2-2H4",
            "M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2" +
                "a1 1 0 0 0 1 1h3",
        ),
        listOf(sparkle(12.5f, 10f, 3.2f)),
    )
}

/** Champagne trophy with a star rising in the cup. */
private val GradesIcon: ImageVector by lazy {
    festiveIcon(
        "Grades",
        listOf(
            "M6 9H4.5a2.5 2.5 0 0 1 0-5H6",
            "M18 9h1.5a2.5 2.5 0 0 0 0-5H18",
            "M4 22h16",
            "M10 14.66V17c0 0.55-0.47 0.98-0.97 1.21C7.85 18.75 7 20.24 7 22",
            "M14 14.66V17c0 0.55 0.47 0.98 0.97 1.21C16.15 18.75 17 20.24 17 22",
            "M18 2H6v7a6 6 0 0 0 12 0V2z",
        ),
        listOf(sparkle(12f, 7.6f, 2.8f)),
    )
}

/** Festive replacement for a nav or hub feature id, or null to keep the default Lucide icon. */
internal fun holidayIcon(featureId: String): ImageVector? = when (featureId) {
    "timetable", "p_tt" -> TimetableIcon
    "attendance", "p_att" -> AttendanceIcon
    "more", "p_more" -> MoreIcon
    "settings" -> SettingsIcon
    "exams" -> ExamsIcon
    "grades" -> GradesIcon
    "calendar" -> CalendarIcon
    else -> null
}
