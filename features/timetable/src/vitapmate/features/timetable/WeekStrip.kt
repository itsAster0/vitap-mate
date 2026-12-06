package vitapmate.features.timetable

import vitapmate.ui.rememberHaptics
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.runtime.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppTheme
import vitapmate.ui.dayOfMonth
import vitapmate.ui.formatDay
import vitapmate.ui.nums
import vitapmate.ui.rememberPillEdges
import vitapmate.ui.system.EXPRESSIVE_ID
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun WeekStrip(dates: List<Int>, today: Int, selectedDay: Int, position: () -> Float, onSelect: (Int) -> Unit, classCounts: List<Int>, examDays: Set<Int>, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val haptics = rememberHaptics()
    val effects = MaterialTheme.motionScheme.fastEffectsSpec<Color>()
    val pillEdges = rememberPillEdges(position)
    val left = pillEdges.left
    val right = pillEdges.right
    val pill = scheme.primary
    val design = AppTheme.design
    val isExpressive = design.controls.id == EXPRESSIVE_ID
    val pillRadius = design.shapes.cornerRadius(22.dp)
    var stripSize by remember { mutableStateOf(IntSize.Zero) }
    val density = LocalDensity.current
    Box(
        modifier
            .fillMaxWidth()
            .onSizeChanged { stripSize = it }
            .testTag("timetable.week"),
    ) {
        if (!isExpressive && stripSize.width > 0 && stripSize.height > 0 && dates.isNotEmpty()) {
            val slot = stripSize.width.toFloat() / dates.size
            val inset = with(density) { 2.dp.toPx() }
            val l = left.value * slot + inset
            val r = right.value * slot - inset
            if (r > l) {
                design.controls.SegmentedPill(
                    modifier = Modifier
                        .offset { IntOffset(l.roundToInt(), 0) }
                        .size(with(density) { (r - l).toDp() }, with(density) { stripSize.height.toDp() }),
                    fill = pill,
                )
            }
        }
        Row(
            Modifier
                .fillMaxWidth()
                .then(
                    if (!isExpressive) Modifier else Modifier.drawBehind {
                        val slot = size.width / dates.size
                        val inset = 2.dp.toPx()
                        val l = left.value * slot + inset
                        val r = right.value * slot - inset
                        if (r > l) drawRoundRect(pill, Offset(l, 0f), Size(r - l, size.height), CornerRadius(pillRadius.toPx()))
                    },
                ),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
        dates.forEachIndexed { index, date ->
            val day = index + 1
            val selected = selectedDay == day
            val isToday = today == day
            val count = classCounts[index]
            val exam = day in examDays
            val free = count == 0 && !exam && !selected && !isToday
            val covered = pillEdges.covered(index)
            val targetCorner = AppTheme.shapes.cornerRadius(if (selected || isToday) 22.dp else 12.dp)
            val corner by animateDpAsState(targetCorner, MaterialTheme.motionScheme.fastSpatialSpec())
            val baseNumber by animateColorAsState(
                when {
                    isToday -> scheme.primary
                    free -> scheme.onSurfaceVariant
                    else -> scheme.onSurface
                },
                effects,
            )
            val number = lerp(baseNumber, scheme.onPrimary, covered)
            val label = lerp(if (isToday) scheme.primary else scheme.onSurfaceVariant, scheme.onPrimary, covered)
            val shape = RoundedCornerShape(corner)
            Column(
                Modifier
                    .weight(1f)
                    .padding(horizontal = 2.dp)
                    .clip(shape)
                    .then(if (isToday && !selected) Modifier.border(1.5.dp, scheme.primary, shape) else Modifier)
                    .selectable(selected, role = Role.Tab, onClick = {
                        if (day != selectedDay) haptics.tick()
                        onSelect(day)
                    })
                    .semantics { contentDescription = "${formatDay(date, "EEEE, d MMMM")}, ${if (count == 0) "no classes" else "$count classes"}" }
                    .testTag("timetable.day.$day")
                    .padding(vertical = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(formatDay(date, "EEE"), style = MaterialTheme.typography.labelMedium, color = label)
                Text("${dayOfMonth(date)}", Modifier.padding(top = 2.dp), style = MaterialTheme.typography.titleMediumEmphasized.nums(), color = number)
                val dotColor = lerp(scheme.onSurfaceVariant, scheme.onPrimary, covered)
                val examColor = AppTheme.tones.warning.base
                val dots = count.coerceAtMost(5)
                Spacer(
                    Modifier
                        .padding(top = 3.dp)
                        .fillMaxWidth()
                        .height(4.dp)
                        .drawBehind {
                            val total = dots + if (exam) 1 else 0
                            if (total == 0) return@drawBehind
                            val d = 4.dp.toPx()
                            val gap = 2.dp.toPx()
                            val r = d / 2f
                            val startX = (size.width - (total * d + (total - 1) * gap)) / 2f
                            val cy = size.height / 2f
                            for (i in 0 until dots) {
                                drawCircle(dotColor, r, Offset(startX + i * (d + gap) + r, cy))
                            }
                            if (exam) {
                                drawCircle(examColor, r, Offset(startX + dots * (d + gap) + r, cy))
                            }
                        },
                )
            }
        }
    }
}
}
