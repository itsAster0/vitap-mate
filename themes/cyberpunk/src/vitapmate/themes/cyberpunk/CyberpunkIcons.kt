package vitapmate.themes.cyberpunk

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

// Drawn in black and recoloured by `Icon(tint = ...)`, like the Lucide vectors they replace.
private val Ink = SolidColor(Color.Black)
private const val STROKE = 1.9f

/** 2×2 circuit-node square centred on ([x], [y]). */
private fun node(x: Float, y: Float): String = "M${x - 1f} ${y - 1f}h2v2h-2z"

/**
 * 24×24 wireframe HUD glyph: square-capped, mitred technical strokes over 45° chamfers, plus
 * filled circuit nodes so the tint covers them as solid pixels.
 */
private fun hudIcon(name: String, strokes: List<String>, nodes: List<String> = emptyList()): ImageVector =
    ImageVector.Builder(
        name = "Cyber.$name",
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).apply {
        strokes.forEach {
            addPath(
                pathData = addPathNodes(it),
                stroke = Ink,
                strokeLineWidth = STROKE,
                strokeLineCap = StrokeCap.Square,
                strokeLineJoin = StrokeJoin.Miter,
                strokeLineMiter = 4f,
            )
        }
        nodes.forEach { addPath(pathData = addPathNodes(it), fill = Ink) }
    }.build()

// Asymmetric HUD panel: small cuts top-left/bottom-right, deep cuts top-right/bottom-left.
private const val PANEL = "M4 4H18L21 7V20L20 21H6L3 18V5Z"
private val CalendarFrame = listOf(PANEL, "M8 2V5", "M16 2V5", "M3 9H21")

private val Timetable: ImageVector by lazy {
    hudIcon(
        "Timetable",
        CalendarFrame,
        listOf(node(7.5f, 13f), node(12f, 13f), node(16.5f, 13f), node(7.5f, 17f), node(12f, 17f), node(16.5f, 17f)),
    )
}

private val Calendar: ImageVector by lazy {
    hudIcon("Calendar", CalendarFrame + "M12 11.5L15.5 15L12 18.5L8.5 15Z")
}

private val Attendance: ImageVector by lazy {
    hudIcon("Attendance", listOf("M12 2.5L19.5 5V12.5L12 21L4.5 12.5V5Z", "M8.5 11.5L11 14L15.5 9.5"))
}

private val More: ImageVector by lazy {
    hudIcon(
        "More",
        listOf(
            "M3 5L5 3H10V10H3Z",
            "M14 3H19L21 5V10H14Z",
            "M3 14H10V21H5L3 19Z",
            "M17.5 13.5L21 17L17.5 20.5L14 17Z",
        ),
    )
}

private val Settings: ImageVector by lazy {
    hudIcon(
        "Settings",
        listOf(
            "M9 3.5H15L20.5 9V15L15 20.5H9L3.5 15V9Z",
            "M12 1V3.5",
            "M12 20.5V23",
            "M1 12H3.5",
            "M20.5 12H23",
            "M12 8.5L15.5 12L12 15.5L8.5 12Z",
        ),
    )
}

private val Exams: ImageVector by lazy {
    hudIcon("Exams", listOf("M5 3H14L19 8V21H5Z", "M14 3V8H19", "M8 12H15", "M8 16H12"), listOf(node(16f, 16f)))
}

private val Marks: ImageVector by lazy {
    hudIcon(
        "Marks",
        listOf("M3 3V21H21", "M7.5 17V13", "M11.5 17V9", "M15.5 17V11", "M19.5 17V8"),
        listOf(node(19.5f, 5f)),
    )
}

private val Grades: ImageVector by lazy {
    hudIcon("Grades", listOf("M5 10L12 5L19 10", "M5 15L12 10L19 15", "M5 20L12 15L19 20"))
}

private val Outing: ImageVector by lazy {
    hudIcon("Outing", listOf("M12 3H6L4 5V19L6 21H12", "M9 12H20.5", "M16.5 8L20.5 12L16.5 16"))
}

private val Biometric: ImageVector by lazy {
    hudIcon(
        "Biometric",
        listOf(
            "M3 8V3H8",
            "M16 3H21V8",
            "M21 16V21H16",
            "M8 21H3V16",
            "M8 16V10.5L12 7.5L16 10.5V13",
            "M12 11.5V17",
        ),
        listOf(node(16f, 16.5f)),
    )
}

private val Mess: ImageVector by lazy {
    hudIcon(
        "Mess",
        listOf("M3 11H21L18 18H6Z", "M8 21H16", "M8 3L9.5 5L8 7", "M12 3L13.5 5L12 7", "M16 3L17.5 5L16 7"),
    )
}

private val Docs: ImageVector by lazy {
    hudIcon("Docs", listOf("M3 4H10L12 6H21V18L18 21H3Z", "M3 10H21", "M7 15H12"), listOf(node(16.5f, 15f)))
}

private val Profile: ImageVector by lazy {
    hudIcon("Profile", listOf("M10 3H14L16 5V9L14 11H10L8 9V5Z", "M4 21V17.5L7 14.5H17L20 17.5V21"))
}

private val Vtop: ImageVector by lazy {
    hudIcon(
        "Vtop",
        listOf("M12 2L20.5 7V17L12 22L3.5 17V7Z", "M12 7.5V12", "M12 12L8 14.5", "M12 12L16 14.5"),
        listOf(node(12f, 7.5f), node(8f, 14.5f), node(16f, 14.5f)),
    )
}

private val CoursePage: ImageVector by lazy {
    hudIcon(
        "CoursePage",
        listOf("M3 5H9.5L12 7L14.5 5H21V19H14.5L12 21L9.5 19H3Z", "M12 7V21", "M6 10H9", "M15 10H18"),
    )
}

/** Bespoke angular HUD glyphs for feature and nav ids; each builds once on first use. */
internal object CyberpunkIcons {
    val Arrow: ImageVector by lazy { hudIcon("Arrow", listOf("M4 12H19", "M13 6L19 12L13 18")) }
    val Check: ImageVector by lazy { hudIcon("Check", listOf("M4.5 12.5L9.5 17.5L19.5 7")) }

    fun forId(featureId: String): ImageVector? = when (featureId) {
        "timetable", "p_tt" -> Timetable
        "attendance", "p_att" -> Attendance
        "more", "p_more" -> More
        "settings" -> Settings
        "exams" -> Exams
        "marks" -> Marks
        "grades" -> Grades
        "calendar" -> Calendar
        "outing" -> Outing
        "biometric" -> Biometric
        "mess", "mess_or_exams" -> Mess
        "docs" -> Docs
        "profile" -> Profile
        "vtop" -> Vtop
        "coursepage" -> CoursePage
        else -> null
    }
}
