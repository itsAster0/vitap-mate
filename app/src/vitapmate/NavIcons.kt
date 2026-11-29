package vitapmate

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.PathNode
import androidx.compose.ui.graphics.vector.VectorGroup
import androidx.compose.ui.graphics.vector.VectorPath
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

private val Black = SolidColor(Color.Black)

/**
 * Returns a filled/active variant of [icon] for the selected tab in [NavBar].
 * Core tabs have bespoke solid-filled vectors matching Lucide's exact 24×24 silhouettes;
 * any other pinned feature derives a bold duotone-filled variant automatically from its paths.
 */
internal fun navFilledIcon(featureId: String, icon: ImageVector): ImageVector = when (featureId) {
    "timetable", "calendar" -> FilledCalendarDays
    "attendance" -> FilledUserCheck
    MORE -> FilledLayoutGrid
    "marks" -> FilledChartColumn
    "grades" -> FilledGraduationCap
    "coursepage" -> FilledBookOpen
    "exams" -> FilledCalendarClock
    else -> autoFilledIcon(icon)
}

private fun icon24(name: String, block: ImageVector.Builder.() -> Unit): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply(block).build()

private fun PathBuilder.roundRect(x: Float, y: Float, w: Float, h: Float, r: Float) {
    moveTo(x + r, y)
    horizontalLineTo(x + w - r)
    arcTo(r, r, 0f, false, true, x + w, y + r)
    verticalLineTo(y + h - r)
    arcTo(r, r, 0f, false, true, x + w - r, y + h)
    horizontalLineTo(x + r)
    arcTo(r, r, 0f, false, true, x, y + h - r)
    verticalLineTo(y + r)
    arcTo(r, r, 0f, false, true, x + r, y)
    close()
}

private fun PathBuilder.circle(cx: Float, cy: Float, r: Float) {
    moveTo(cx + r, cy)
    arcTo(r, r, 0f, true, false, cx - r, cy)
    arcTo(r, r, 0f, true, false, cx + r, cy)
    close()
}

/** Solid calendar matching Lucide.CalendarDays: filled header + body with knocked-out day dots. */
private val FilledCalendarDays: ImageVector by lazy {
    icon24("FilledCalendarDays") {
        path(stroke = Black, strokeLineWidth = 2.2f, strokeLineCap = StrokeCap.Round) {
            moveTo(8f, 2f); verticalLineTo(5.5f)
            moveTo(16f, 2f); verticalLineTo(5.5f)
        }
        // Header band.
        path(fill = Black) {
            moveTo(5f, 4f)
            horizontalLineTo(19f)
            arcTo(2.2f, 2.2f, 0f, false, true, 21.2f, 6.2f)
            verticalLineTo(9.1f)
            horizontalLineTo(2.8f)
            verticalLineTo(6.2f)
            arcTo(2.2f, 2.2f, 0f, false, true, 5f, 4f)
            close()
        }
        // Body with knocked-out 3×2 day dots.
        path(fill = Black, pathFillType = PathFillType.EvenOdd) {
            moveTo(2.8f, 10.6f)
            horizontalLineTo(21.2f)
            verticalLineTo(19.8f)
            arcTo(2.2f, 2.2f, 0f, false, true, 19f, 22f)
            horizontalLineTo(5f)
            arcTo(2.2f, 2.2f, 0f, false, true, 2.8f, 19.8f)
            close()
            for (rowY in listOf(14.3f, 18.2f)) {
                for (colX in listOf(7.8f, 12f, 16.2f)) {
                    circle(colX, rowY, 1.15f)
                }
            }
        }
    }
}

/** Solid person with bold checkmark matching Lucide.UserCheck. */
private val FilledUserCheck: ImageVector by lazy {
    icon24("FilledUserCheck") {
        path(fill = Black) { circle(9f, 7f, 4.3f) }
        path(fill = Black) {
            moveTo(2f, 20.2f)
            verticalLineTo(19f)
            arcTo(4.2f, 4.2f, 0f, false, true, 6.2f, 14.8f)
            horizontalLineTo(11.8f)
            arcTo(4.2f, 4.2f, 0f, false, true, 16f, 19f)
            verticalLineTo(20.2f)
            arcTo(1.2f, 1.2f, 0f, false, true, 14.8f, 21.4f)
            horizontalLineTo(3.2f)
            arcTo(1.2f, 1.2f, 0f, false, true, 2f, 20.2f)
            close()
        }
        path(stroke = Black, strokeLineWidth = 2.5f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
            moveTo(16f, 11.2f)
            lineTo(18.2f, 13.4f)
            lineTo(22.2f, 9.2f)
        }
    }
}

/** Four solid rounded tiles matching Lucide.LayoutGrid. */
private val FilledLayoutGrid: ImageVector by lazy {
    icon24("FilledLayoutGrid") {
        path(fill = Black) {
            roundRect(2.6f, 2.6f, 7.8f, 7.8f, 2f)
            roundRect(13.6f, 2.6f, 7.8f, 7.8f, 2f)
            roundRect(13.6f, 13.6f, 7.8f, 7.8f, 2f)
            roundRect(2.6f, 13.6f, 7.8f, 7.8f, 2f)
        }
    }
}

/** Solid rounded chart bars over an L-axis matching Lucide.ChartColumn. */
private val FilledChartColumn: ImageVector by lazy {
    icon24("FilledChartColumn") {
        path(stroke = Black, strokeLineWidth = 2.2f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round) {
            moveTo(3f, 3f); verticalLineTo(19f)
            arcTo(2f, 2f, 0f, false, false, 5f, 21f)
            horizontalLineTo(21f)
        }
        path(fill = Black) {
            roundRect(7.2f, 12.2f, 3.2f, 6.2f, 1.1f)
            roundRect(12.2f, 6.2f, 3.2f, 12.2f, 1.1f)
            roundRect(17.2f, 9.5f, 3.2f, 8.9f, 1.1f)
        }
    }
}

/** Solid cap diamond and base band matching Lucide.GraduationCap. */
private val FilledGraduationCap: ImageVector by lazy {
    icon24("FilledGraduationCap") {
        path(fill = Black) {
            moveTo(12f, 3.6f)
            lineTo(22.2f, 8.8f)
            arcTo(0.8f, 0.8f, 0f, false, true, 22.2f, 10.2f)
            lineTo(12f, 15.4f)
            lineTo(1.8f, 10.2f)
            arcTo(0.8f, 0.8f, 0f, false, true, 1.8f, 8.8f)
            close()
        }
        path(fill = Black) {
            moveTo(6f, 13.6f)
            lineTo(12f, 16.7f)
            lineTo(18f, 13.6f)
            verticalLineTo(17.5f)
            curveTo(18f, 19.3f, 15.3f, 20.6f, 12f, 20.6f)
            curveTo(8.7f, 20.6f, 6f, 19.3f, 6f, 17.5f)
            close()
        }
        path(stroke = Black, strokeLineWidth = 2.1f, strokeLineCap = StrokeCap.Round) {
            moveTo(22f, 10f); verticalLineTo(16.5f)
        }
    }
}

/** Solid twin open pages matching Lucide.BookOpenText. */
private val FilledBookOpen: ImageVector by lazy {
    icon24("FilledBookOpen") {
        path(fill = Black) {
            moveTo(2.4f, 4.2f)
            horizontalLineTo(7.8f)
            arcTo(3.6f, 3.6f, 0f, false, true, 11.3f, 7.8f)
            verticalLineTo(20.4f)
            arcTo(2.8f, 2.8f, 0f, false, false, 8.6f, 18.2f)
            horizontalLineTo(2.4f)
            arcTo(0.8f, 0.8f, 0f, false, true, 1.6f, 17.4f)
            verticalLineTo(5f)
            arcTo(0.8f, 0.8f, 0f, false, true, 2.4f, 4.2f)
            close()
        }
        path(fill = Black) {
            moveTo(21.6f, 4.2f)
            horizontalLineTo(16.2f)
            arcTo(3.6f, 3.6f, 0f, false, false, 12.7f, 7.8f)
            verticalLineTo(20.4f)
            arcTo(2.8f, 2.8f, 0f, false, true, 15.4f, 18.2f)
            horizontalLineTo(21.6f)
            arcTo(0.8f, 0.8f, 0f, false, false, 22.4f, 17.4f)
            verticalLineTo(5f)
            arcTo(0.8f, 0.8f, 0f, false, false, 21.6f, 4.2f)
            close()
        }
    }
}

/** Solid calendar with clock badge matching Lucide.CalendarClock. */
private val FilledCalendarClock: ImageVector by lazy {
    icon24("FilledCalendarClock") {
        path(stroke = Black, strokeLineWidth = 2.2f, strokeLineCap = StrokeCap.Round) {
            moveTo(8f, 2f); verticalLineTo(5.5f)
            moveTo(16f, 2f); verticalLineTo(5.5f)
        }
        path(fill = Black) {
            moveTo(5f, 4f)
            horizontalLineTo(19f)
            arcTo(2.2f, 2.2f, 0f, false, true, 21.2f, 6.2f)
            verticalLineTo(9f)
            horizontalLineTo(2.8f)
            verticalLineTo(6.2f)
            arcTo(2.2f, 2.2f, 0f, false, true, 5f, 4f)
            close()
        }
        // Lower-left calendar body, leaving room for the clock badge.
        path(fill = Black) {
            moveTo(2.8f, 10.5f)
            horizontalLineTo(12f)
            arcTo(6.8f, 6.8f, 0f, false, false, 9.6f, 21.8f)
            horizontalLineTo(5f)
            arcTo(2.2f, 2.2f, 0f, false, true, 2.8f, 19.6f)
            close()
        }
        // Solid clock circle with knocked-out hands.
        path(fill = Black, pathFillType = PathFillType.EvenOdd) {
            circle(16.4f, 16.4f, 5.6f)
            roundRect(15.6f, 13.3f, 1.6f, 3.9f, 0.8f)
            roundRect(15.6f, 15.6f, 3.6f, 1.6f, 0.8f)
        }
    }
}

/** Fallback: derives a bolder duotone-filled ImageVector from any stroke-only Lucide icon. */
private fun autoFilledIcon(icon: ImageVector): ImageVector {
    val builder = ImageVector.Builder(
        name = "${icon.name}.filled",
        defaultWidth = icon.defaultWidth,
        defaultHeight = icon.defaultHeight,
        viewportWidth = icon.viewportWidth,
        viewportHeight = icon.viewportHeight,
    )
    fun addGroup(group: VectorGroup) {
        for (i in 0 until group.size) {
            when (val node = group[i]) {
                is VectorGroup -> addGroup(node)
                is VectorPath -> {
                    val closed = node.pathData.any { it is PathNode.Close }
                    builder.addPath(
                        pathData = node.pathData,
                        pathFillType = node.pathFillType,
                        name = node.name,
                        fill = if (closed) node.fill ?: node.stroke ?: Black else node.fill,
                        fillAlpha = if (closed && node.fill == null) 0.34f else node.fillAlpha,
                        stroke = node.stroke,
                        strokeAlpha = node.strokeAlpha,
                        strokeLineWidth = if (node.strokeLineWidth > 0f) node.strokeLineWidth * 1.25f else node.strokeLineWidth,
                        strokeLineCap = node.strokeLineCap,
                        strokeLineJoin = node.strokeLineJoin,
                        strokeLineMiter = node.strokeLineMiter,
                    )
                }
            }
        }
    }
    addGroup(icon.root)
    return builder.build()
}
