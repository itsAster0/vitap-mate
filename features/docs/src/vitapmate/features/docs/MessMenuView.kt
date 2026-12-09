package vitapmate.features.docs

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.ChevronLeft
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.ChevronUp
import com.composables.icons.lucide.ClipboardList
import com.composables.icons.lucide.Coffee
import com.composables.icons.lucide.Cookie
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Moon
import com.composables.icons.lucide.Soup
import com.composables.icons.lucide.UtensilsCrossed
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import androidx.compose.ui.graphics.vector.ImageVector
import vitapmate.core.Meal
import vitapmate.core.MealWindow
import vitapmate.core.MessItem
import vitapmate.core.MessMenu
import vitapmate.core.MessSheet
import vitapmate.core.currentOrNextMeal
import vitapmate.data.MessTimings
import vitapmate.data.epochDayOf
import vitapmate.data.minuteOf
import vitapmate.ui.AppTheme
import vitapmate.ui.EmptyView
import vitapmate.ui.IconAction
import vitapmate.ui.PressScale
import vitapmate.ui.ProgressBar
import vitapmate.ui.Space
import vitapmate.ui.Surface
import vitapmate.ui.Tone
import vitapmate.ui.ToneBadge
import vitapmate.ui.clock
import vitapmate.ui.dayOfMonth
import vitapmate.ui.formatDay
import vitapmate.ui.formatMinutes
import vitapmate.ui.is24Hour
import vitapmate.ui.isoWeekday
import vitapmate.ui.nums
import vitapmate.ui.rememberNow

internal fun mealIcon(meal: Meal): ImageVector = when (meal) {
    Meal.BREAKFAST -> Lucide.Coffee
    Meal.LUNCH -> Lucide.Soup
    Meal.SNACKS -> Lucide.Cookie
    Meal.DINNER -> Lucide.Moon
}

@Composable
internal fun MessMenuView(menu: MessMenu, sheetIndex: Int, inTab: Boolean, header: @Composable () -> Unit = {}) {
    val now by rememberNow()
    val today = epochDayOf(now)
    val todayDate = remember(today) { civilDateOf(today) }
    val year = menu.year ?: todayDate.year
    val month = menu.month ?: todayDate.month
    val sheet = menu.sheets[sheetIndex.coerceIn(0, menu.sheets.lastIndex)]
    val windows = MessTimings.windows
    val minute = minuteOf(now)
    val first = epochDay(year, month, 1)
    val last = epochDay(year, month + 1, 1) - 1
    var selected by rememberSaveable { mutableIntStateOf(if (today in first..last) today else first) }
    var showRules by rememberSaveable { mutableStateOf(false) }
    var timings by remember { mutableStateOf(false) }
    // Scroll to the meal on now (or next) once per open, not on every tick or day switch.
    var focused by rememberSaveable { mutableStateOf(false) }
    val list = rememberLazyListState()
    var listAt by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var focusAt by remember { mutableStateOf<LayoutCoordinates?>(null) }
    // Centres the meal in the list's visible part (the end of the list stops it short), its top kept in
    // view when it is taller. Scrolls only this list: bringIntoView also moved the tab pager mid-glide.
    LaunchedEffect(Unit) {
        if (focused) return@LaunchedEffect
        val card = snapshotFlow { focusAt?.takeIf { it.isAttached } }.filterNotNull().first()
        val box = listAt?.takeIf { it.isAttached } ?: return@LaunchedEffect
        val bounds = box.localBoundingBoxOf(card, clipBounds = false)
        val visibleCentre = (box.size.height - list.layoutInfo.afterContentPadding) / 2f
        list.animateScrollBy((bounds.center.y - visibleCentre).coerceAtMost(bounds.top))
        focused = true
    }
    LazyColumn(Modifier.testTag("docs.mess").onPlaced { listAt = it }, state = list, contentPadding = PaddingValues(Space.md, Space.sm, Space.md, 96.dp)) {
        item { header() }
        if (menu.sheets.size > 1) item {
            Text(sheet.name, Modifier.padding(start = 2.dp, bottom = Space.sm), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        item { WeekStrip(first, last, today, selected) { selected = it } }
        item("day") {
            AnimatedContent(
                selected,
                transitionSpec = {
                    val dir = if (targetState > initialState) 1 else -1
                    (slideInHorizontally(spring(Spring.DampingRatioLowBouncy, Spring.StiffnessMediumLow)) { it / 3 * dir } + fadeIn()) togetherWith
                        (slideOutHorizontally(spring(stiffness = Spring.StiffnessMedium)) { -it / 3 * dir } + fadeOut())
                },
                label = "day",
            ) { day ->
                val dom = day - first + 1
                val onToday = day == today
                val focusMeal = if (onToday) currentOrNextMeal(minute, windows) else null
                Column {
                    Text(
                        when {
                            onToday && inTab -> mealsStand(focusMeal, minute, windows)
                            onToday -> "Today"
                            else -> formatDay(day, "EEEE")
                        },
                        Modifier.padding(start = 2.dp, top = Space.lg, bottom = if (onToday && inTab) Space.md else 0.dp),
                        style = MaterialTheme.typography.headlineMediumEmphasized,
                    )
                    if (!(onToday && inTab)) Text(
                        formatDay(day, if (onToday) "EEEE, d MMMM" else "d MMMM"),
                        Modifier.padding(start = 2.dp, bottom = Space.md),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (!sheet.hasDay(dom)) {
                        EmptyView(Lucide.UtensilsCrossed, "No menu for this day")
                    } else {
                        val end = MaterialTheme.shapes.extraLarge.topStart
                        val inner = CornerSize(AppTheme.shapes.cornerRadius(8.dp))
                        Meal.entries.forEach { meal ->
                            val status = when {
                                focusMeal == null -> if (onToday) MealStatus.Past else MealStatus.Normal
                                meal == focusMeal -> if (minute >= windows[meal.ordinal].start) MealStatus.Now else MealStatus.Next
                                meal.ordinal < focusMeal.ordinal -> MealStatus.Past
                                else -> MealStatus.Normal
                            }
                            val shape = RoundedCornerShape(
                                topStart = if (meal.ordinal == 0) end else inner,
                                topEnd = if (meal.ordinal == 0) end else inner,
                                bottomEnd = if (meal.ordinal == Meal.entries.lastIndex) end else inner,
                                bottomStart = if (meal.ordinal == Meal.entries.lastIndex) end else inner,
                            )
                            val at = if (meal == focusMeal) Modifier.onPlaced { focusAt = it } else Modifier
                            MealCard(meal, sheet.itemsFor(dom, meal), windows[meal.ordinal], status, minute, Modifier.padding(bottom = 3.dp).then(at), shape = shape, onTimes = { timings = true })
                        }
                    }
                }
            }
        }
        if (sheet.instructions.isNotEmpty()) {
            item {
                Surface(
                    Modifier.fillMaxWidth().padding(top = Space.sm).clip(MaterialTheme.shapes.extraLarge).testTag("docs.mess.rules"),
                    onPress = { showRules = !showRules },
                    padding = PaddingValues(Space.lg),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Lucide.ClipboardList, null, Modifier.size(18.dp))
                        Spacer(Modifier.width(Space.md))
                        Text("Mess instructions (${sheet.instructions.size})", Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                        Icon(if (showRules) Lucide.ChevronUp else Lucide.ChevronDown, null, Modifier.size(18.dp))
                    }
                }
            }
            item {
                AnimatedVisibility(showRules) {
                    Column(Modifier.padding(Space.sm)) {
                        sheet.instructions.forEachIndexed { i, rule ->
                            Text("${i + 1}. $rule", Modifier.padding(bottom = Space.sm), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }
    }
    if (timings) MessTimingsSheet { timings = false }
}

@Composable
internal fun UpNext(menu: MessMenu, sheet: MessSheet) {
    val now by rememberNow()
    val today = epochDayOf(now)
    val minute = minuteOf(now)
    val windows = MessTimings.windows
    val next = currentOrNextMeal(minute, windows)
    val meal = next ?: Meal.BREAKFAST
    val day = if (next == null) today + 1 else today
    val date = civilDateOf(day)
    // Whether the menu has ended is Rust's (MessPhase); a day outside its month lists nothing.
    val inMonth = (menu.year ?: date.year) == date.year && (menu.month ?: date.month) == date.month
    val window = windows[meal.ordinal]
    Column(Modifier.verticalScroll(rememberScrollState()).padding(Space.md)) {
        MealCard(
            meal,
            if (inMonth) sheet.itemsFor(date.day, meal) else emptyList(),
            window,
            if (day == today && minute >= window.start) MealStatus.Now else MealStatus.Next,
            minute,
            framed = false,
            whenLabel = "Tomorrow".takeIf { day != today },
            shape = MaterialTheme.shapes.extraLarge,
        )
    }
}

private fun mealsStand(meal: Meal?, minute: Int, windows: List<MealWindow>): String {
    meal ?: return "Done for today"
    val window = windows[meal.ordinal]
    return if (minute >= window.start) "${meal.label()} now · ends in ${formatMinutes(window.end - minute)}"
    else "${meal.label()} in ${formatMinutes(window.start - minute)}"
}

@Composable
private fun WeekStrip(first: Int, last: Int, today: Int, selected: Int, onSelect: (Int) -> Unit) {
    val monday = selected - isoWeekday(selected) + 1
    val week = (0 until 7).map { monday + it }
    val scheme = MaterialTheme.colorScheme
    fun step(weeks: Int) = onSelect((selected + 7 * weeks).coerceIn(first, last))
    Row(Modifier.fillMaxWidth().testTag("docs.mess.week"), verticalAlignment = Alignment.CenterVertically) {
        IconAction(Lucide.ChevronLeft, if (monday > first) ({ step(-1) }) else null, "Previous week", Modifier.width(32.dp))
        week.forEach { date ->
            val outside = date < first || date > last
            val isSelected = date == selected
            val fill by animateColorAsState(if (isSelected) scheme.primary else Color.Transparent, spring(stiffness = Spring.StiffnessMediumLow))
            val corner by animateDpAsState(AppTheme.shapes.cornerRadius(if (isSelected) 27.dp else 12.dp), spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMedium))
            PressScale({ if (!outside) onSelect(date) }, Modifier.weight(1f).padding(horizontal = 2.dp), formatDay(date, "EEEE, d MMMM"), scale = 0.94f) {
                Column(
                    Modifier.fillMaxWidth().height(54.dp).background(fill, RoundedCornerShape(corner))
                        .then(if (date == today && !isSelected) Modifier.border(1.5.dp, scheme.primary.copy(alpha = 0.5f), RoundedCornerShape(corner)) else Modifier)
                        .alpha(if (outside) 0.25f else 1f)
                        .testTag("docs.mess.day.${date - first + 1}"),
                    verticalArrangement = Arrangement.Center,
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(formatDay(date, "EEE").uppercase(), style = MaterialTheme.typography.labelSmall, color = if (isSelected) scheme.onPrimary.copy(alpha = 0.7f) else scheme.onSurfaceVariant)
                    Text(
                        "${dayOfMonth(date)}",
                        style = MaterialTheme.typography.titleMediumEmphasized.nums(),
                        color = when {
                            isSelected -> scheme.onPrimary
                            date == today -> scheme.primary
                            else -> scheme.onSurface
                        },
                    )
                }
            }
        }
        IconAction(Lucide.ChevronRight, if (week.last() < last) ({ step(1) }) else null, "Next week", Modifier.width(32.dp))
    }
}

private enum class MealStatus { Normal, Past, Now, Next }

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MealCard(
    meal: Meal,
    items: List<MessItem>,
    window: MealWindow,
    status: MealStatus,
    minute: Int,
    modifier: Modifier = Modifier,
    framed: Boolean = true,
    whenLabel: String? = null,
    shape: Shape = MaterialTheme.shapes.small,
    onTimes: (() -> Unit)? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val accent = AppTheme.tones.accentTone
    val live = status == MealStatus.Now || status == MealStatus.Next
    val hero = live && framed
    val h24 = is24Hour()
    val container by animateColorAsState(if (hero) accent.subtle else AppTheme.colors.card, spring(stiffness = Spring.StiffnessMediumLow))
    val content = scheme.onSurface
    val secondary = if (hero) accent.onSubtle else content.copy(alpha = 0.72f)
    val body = @Composable {
        Column {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (framed) {
                    val icon = mealIcon(meal)
                    Box(Modifier.size(40.dp).background(if (hero) AppTheme.colors.card else scheme.surfaceContainerHigh, CircleShape), Alignment.Center) {
                        Icon(icon, null, Modifier.size(20.dp), tint = if (hero) accent.base else scheme.onSurfaceVariant)
                    }
                    Spacer(Modifier.width(Space.md))
                }
                Column(Modifier.weight(1f)) {
                    Text(
                        listOfNotNull(whenLabel, meal.label()).joinToString(" · "),
                        style = if (hero) MaterialTheme.typography.headlineSmallEmphasized else MaterialTheme.typography.titleMediumEmphasized,
                        color = content,
                    )
                    Text(
                        "${clock(window.start, h24)} – ${clock(window.end, h24)}",
                        if (onTimes == null) Modifier else Modifier.clip(AppTheme.shapes.chip).clickable(onClickLabel = "Mess timings", onClick = onTimes),
                        style = MaterialTheme.typography.labelMedium.nums(),
                        color = secondary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (status == MealStatus.Now) ToneBadge("Now", tone = accent, solid = true)
                // On the hero the subtle fill would vanish, so Next sits on the inset instead.
                if (status == MealStatus.Next) ToneBadge("Next", tone = if (hero) Tone(accent.base, scheme.surfaceContainerLowest.copy(alpha = 0.7f), accent.onSubtle) else accent)
            }
            if (hero && status == MealStatus.Now && window.end > window.start) {
                ProgressBar((minute - window.start).toFloat() / (window.end - window.start), AppTheme.tones.accent, Modifier.padding(top = Space.md))
                Text(
                    "Ends in ${formatMinutes((window.end - minute).coerceAtLeast(0))}",
                    Modifier.padding(top = 6.dp),
                    style = MaterialTheme.typography.labelMedium.nums(),
                    color = secondary,
                )
            }
            Spacer(Modifier.height(Space.md))
            if (items.isEmpty()) {
                Text("Nothing listed", style = MaterialTheme.typography.bodyMedium, color = secondary)
            } else {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) { items.forEach { ItemPill(it, hero) } }
            }
        }
    }
    if (!framed) return body()
    val fade by animateFloatAsState(if (status == MealStatus.Past) 0.55f else 1f, spring(stiffness = Spring.StiffnessMediumLow))
    Box(
        modifier.fillMaxWidth().alpha(fade).background(container, shape).padding(horizontal = 18.dp, vertical = Space.lg)
            .testTag("docs.mess.meal.${meal.name.lowercase()}"),
    ) { body() }
}

@Composable
internal fun ItemPill(item: MessItem, onLive: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.background(if (onLive) scheme.surfaceContainerLowest.copy(alpha = 0.7f) else scheme.surfaceContainerHigh, AppTheme.shapes.chip)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (item.nonVeg) {
            Box(Modifier.size(7.dp).background(AppTheme.tones.danger.base, CircleShape))
            Spacer(Modifier.width(6.dp))
        }
        Text(item.name, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurface)
    }
}

private data class CivilParts(val year: Int, val month: Int, val day: Int)

// Howard Hinnant's civil_from_days: exact proleptic Gregorian conversion from Unix epoch day.
private fun civilDateOf(epochDay: Int): CivilParts {
    val z = epochDay.toLong() + 719468L
    val era = (if (z >= 0L) z else z - 146096L) / 146097L
    val doe = z - era * 146097L
    val yoe = (doe - doe / 1460L + doe / 36524L - doe / 146096L) / 365L
    val y = yoe + era * 400L
    val doy = doe - (365L * yoe + yoe / 4L - yoe / 100L)
    val mp = (5L * doy + 2L) / 153L
    val d = doy - (153L * mp + 2L) / 5L + 1L
    val m = mp + if (mp < 10L) 3L else -9L
    val year = y + if (m <= 2L) 1L else 0L
    return CivilParts(year.toInt(), m.toInt(), d.toInt())
}

// Howard Hinnant's days_from_civil: exact proleptic Gregorian Unix epoch day (normalizes month overflow).
internal fun epochDay(year: Int, month: Int, day: Int): Int {
    val zeroBased = month - 1
    val normYear = year + zeroBased.floorDiv(12)
    val normMonth = zeroBased.mod(12) + 1
    val y = normYear.toLong() - if (normMonth <= 2) 1L else 0L
    val era = (if (y >= 0L) y else y - 399L) / 400L
    val yoe = y - era * 400L
    val m = normMonth.toLong()
    val doy = (153L * (m + if (m > 2L) -3L else 9L) + 2L) / 5L + day.toLong() - 1L
    val doe = yoe * 365L + yoe / 4L - yoe / 100L + doy
    return (era * 146097L + doe - 719468L).toInt()
}
