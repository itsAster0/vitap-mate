package vitapmate.features.calendar

import androidx.compose.animation.*
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.pager.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.ChevronLeft
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Lucide
import vitapmate.core.CalendarDay
import vitapmate.core.CalendarMonth
import vitapmate.ui.IconAction
import vitapmate.ui.MonthWeekHeight
import vitapmate.ui.Space
import vitapmate.ui.Surface
import vitapmate.ui.WeekdayHeader
import vitapmate.ui.formatDay
import vitapmate.ui.nums
import vitapmate.ui.system.IconActionKind

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun MonthCard(
    months: List<CalendarMonth>,
    pager: PagerState,
    today: Int,
    selected: Int?,
    onDay: (CalendarDay) -> Unit,
    onStep: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val motion = MaterialTheme.motionScheme
    val scheme = MaterialTheme.colorScheme
    val page = pager.currentPage.coerceIn(months.indices)
    val month = months[page]
    Surface(modifier.fillMaxWidth(), padding = PaddingValues(start = Space.sm, top = Space.sm, end = Space.sm, bottom = Space.md)) {
        Column {
            Row(Modifier.padding(start = Space.xs), verticalAlignment = Alignment.CenterVertically) {
                AnimatedContent(
                    page,
                    Modifier.weight(1f),
                    transitionSpec = {
                        val dir = if (targetState > initialState) 1 else -1
                        val slide = motion.fastSpatialSpec<IntOffset>()
                        (slideInHorizontally(slide) { it / 4 * dir } + fadeIn(motion.fastEffectsSpec())) togetherWith
                            (slideOutHorizontally(slide) { -it / 4 * dir } + fadeOut(motion.fastEffectsSpec()))
                    },
                    label = "month-title",
                ) { i ->
                    val first = months[i].days.first().day
                    Text(
                        buildAnnotatedString {
                            append(formatDay(first, "MMMM"))
                            withStyle(SpanStyle(color = scheme.onSurfaceVariant, fontWeight = FontWeight.Medium)) { append(" ${formatDay(first, "yyyy")}") }
                        },
                        Modifier.fillMaxWidth(),
                        style = MaterialTheme.typography.headlineSmallEmphasized.nums(),
                        color = scheme.onSurface,
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                    IconAction(
                        onPress = if (page > 0) ({ onStep(-1) }) else null,
                        label = "Previous month",
                        modifier = Modifier.size(40.dp).testTag("calendar.prev"),
                        kind = IconActionKind.Tonal,
                    ) { Icon(Lucide.ChevronLeft, "Previous month", Modifier.size(20.dp)) }
                    IconAction(
                        onPress = if (page < months.lastIndex) ({ onStep(1) }) else null,
                        label = "Next month",
                        modifier = Modifier.size(40.dp).testTag("calendar.next"),
                        kind = IconActionKind.Tonal,
                    ) { Icon(Lucide.ChevronRight, "Next month", Modifier.size(20.dp)) }
                }
            }
            Spacer(Modifier.height(Space.md))
            WeekdayHeader()
            val height by animateDpAsState(MonthWeekHeight * weeksIn(month), motion.defaultSpatialSpec(), label = "grid-height")
            HorizontalPager(
                pager,
                Modifier.fillMaxWidth().height(height).clipToBounds(),
                verticalAlignment = Alignment.Top,
                flingBehavior = PagerDefaults.flingBehavior(pager, snapAnimationSpec = motion.defaultSpatialSpec()),
                key = { months[it].month },
            ) { i ->
                MonthGrid(months[i], today, selected, onDay, Modifier.testTag("calendar.month.${months[i].month}"))
            }
            val day = month.days.firstOrNull { it.day == selected }
            AnimatedVisibility(day != null, enter = expandVertically(motion.defaultSpatialSpec()) + fadeIn(), exit = shrinkVertically(motion.fastSpatialSpec()) + fadeOut()) {
                day?.let { DayLine(it, today, Modifier.padding(top = Space.sm)) }
            }
            Spacer(Modifier.height(Space.md))
            Legend()
        }
    }
}
