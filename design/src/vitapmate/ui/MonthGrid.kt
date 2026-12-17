package vitapmate.ui

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*

/**
 * One day of a [MonthGrid]. Days side by side with the same [band] share one pill in [tone], drawn
 * as an outline when [hollow]. [label] is read out after the date.
 */
data class MonthDay(
    val day: Int,
    val tone: Tone? = null,
    val hollow: Boolean = false,
    val label: String = "",
    val band: Any? = tone,
)

/** The height of each of a [MonthGrid]'s weeks. */
val MonthWeekHeight: Dp = 46.dp

private val BAND_HEIGHT = 40.dp

/** How many rows a month of [length] days takes when it starts on [first] (an epoch day). */
fun monthWeeks(first: Int, length: Int = daysInMonth(first)): Int = (sundayIndex(first) + length + 6) / 7

private fun sundayIndex(day: Int): Int = (day + 4).mod(7)

/** [days] in order from the month's first; [today] and [selected] are epoch days too. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun MonthGrid(days: List<MonthDay>, today: Int, selected: Int?, onDay: ((Int) -> Unit)?, tag: String, modifier: Modifier = Modifier) {
    val first = days.firstOrNull()?.day ?: return
    val lead = sundayIndex(first)
    val todayShape = MaterialShapes.Cookie9Sided.toShape()
    Column(modifier.fillMaxWidth()) {
        repeat(monthWeeks(first, days.size)) { week ->
            Row(Modifier.fillMaxWidth()) {
                repeat(7) { col ->
                    val at = week * 7 + col - lead
                    val day = days.getOrNull(at)
                    Box(Modifier.weight(1f).height(MonthWeekHeight), Alignment.Center) {
                        if (day != null) {
                            val runStart = col == 0 || days.getOrNull(at - 1)?.band != day.band
                            val runEnd = col == 6 || days.getOrNull(at + 1)?.band != day.band
                            DayCell(day, runStart, runEnd, day.day == today, day.day < today, day.day == selected, todayShape, onDay, tag)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun DayCell(
    day: MonthDay,
    runStart: Boolean,
    runEnd: Boolean,
    isToday: Boolean,
    past: Boolean,
    selected: Boolean,
    todayShape: Shape,
    onDay: ((Int) -> Unit)?,
    tag: String,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val tone = day.tone
    val filled = tone != null && !day.hollow
    val pastAlpha = if (past) 0.55f else 1f
    val label = remember(day.day, day.label) {
        formatDay(day.day, "EEEE d MMMM") + (day.label.takeIf { it.isNotBlank() }?.let { ", $it" } ?: "")
    }
    val dayNumber = remember(day.day) { "${dayOfMonth(day.day)}" }
    val date = remember(day.day) { formatDay(day.day, "yyyy-MM-dd") }
    Box(
        Modifier.fillMaxWidth().height(BAND_HEIGHT)
            .testTag("$tag.day.$date")
            .tappable(onDay?.let { { it(day.day) } }, label, Role.Button)
            .then(
                if (tone == null) Modifier
                else Modifier.clipToBounds().drawBehind {
                    // One rounded rect per cell; a side that continues the run reaches past the
                    // clip, so only the run's ends show their corners.
                    val (roundLeft, roundRight) = if (layoutDirection == LayoutDirection.Ltr) runStart to runEnd else runEnd to runStart
                    val stroke = if (filled) 0f else 1.5.dp.toPx()
                    val radius = BAND_HEIGHT.toPx() / 2
                    val left = if (roundLeft) stroke / 2 else -radius * 2
                    val right = if (roundRight) size.width - stroke / 2 else size.width + radius * 2
                    drawRoundRect(
                        (if (filled) tone.subtle else tone.base).copy(alpha = pastAlpha),
                        Offset(left, stroke / 2),
                        Size(right - left, size.height - stroke),
                        CornerRadius(radius - stroke / 2),
                        style = if (filled) Fill else Stroke(stroke),
                    )
                },
            ),
        Alignment.Center,
    ) {
        val baseColor = when {
            isToday -> scheme.onPrimary
            filled -> tone.onSubtle
            day.hollow || past -> scheme.onSurfaceVariant
            else -> scheme.onSurface
        }
        val textColor = if (tone != null && past && !isToday) baseColor.copy(alpha = pastAlpha) else baseColor
        Box(
            Modifier.size(36.dp)
                .then(if (isToday) Modifier.background(scheme.primary, todayShape) else Modifier)
                .then(if (selected) Modifier.border(2.dp, tones.accent, MaterialTheme.shapes.medium) else Modifier),
            Alignment.Center,
        ) {
            Text(
                dayNumber,
                style = MaterialTheme.typography.bodyMedium.nums(
                    fontWeight = if (isToday) FontWeight.Bold else FontWeight.Medium,
                    color = textColor,
                ),
            )
        }
    }
}
