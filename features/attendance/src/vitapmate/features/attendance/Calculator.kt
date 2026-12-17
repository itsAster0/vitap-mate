package vitapmate.features.attendance

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.X
import com.composables.icons.lucide.Check
import vitapmate.ui.connected
import vitapmate.ui.formatDay
import androidx.compose.runtime.*
import vitapmate.ui.Tone
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.geometry.*
import androidx.compose.foundation.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.CalendarDays
import com.composables.icons.lucide.ChevronUp
import vitapmate.core.PlanDay
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import kotlin.math.floor
import vitapmate.core.AttendanceCourse
import vitapmate.core.AttendancePlan
import vitapmate.core.attendanceGoalSplit
import vitapmate.core.attendanceThreshold
import vitapmate.core.projectAttendance
import vitapmate.observability.logAction
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.ChoiceChip
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.IconAction
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.SectionCard
import vitapmate.ui.Space
import vitapmate.ui.Stepper
import vitapmate.ui.nums
import vitapmate.ui.system.IconActionKind

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun Calculator(course: AttendanceCourse, plans: List<AttendancePlan>, modifier: Modifier = Modifier, pendingOd: Int = 0) {
    val scope = rememberCoroutineScope()
    val tones = AppTheme.tones
    var attend by rememberSaveable(course.key) { mutableIntStateOf(0) }
    var skip by rememberSaveable(course.key) { mutableIntStateOf(0) }
    // Seeded from the classes marked OD pending; still adjustable as a what-if.
    var od by rememberSaveable(course.key, pendingOd) { mutableIntStateOf(pendingOd) }
    var picked by rememberSaveable(course.key) { mutableStateOf(emptyList<Int>()) }
    var going by rememberSaveable(course.key) { mutableStateOf(emptyList<Int>()) }
    val threshold = remember { attendanceThreshold() }
    val goals = remember(threshold) { listOf(threshold, 80, 85, 90).distinct().sorted() }
    var target by rememberSaveable(course.key) { mutableIntStateOf(0) }
    var goal by rememberSaveable(course.key) { mutableIntStateOf(threshold) }
    var calendar by rememberSaveable(course.key) { mutableStateOf(false) }
    val days = plans.lastOrNull()?.days.orEmpty()
    val pickedClasses = days.filter { it.day in picked }.sumOf { it.classes }
    val missing = skip + pickedClasses
    val goingClasses = days.filter { it.day in going }.sumOf { it.classes }
    val attending = attend + goingClasses
    val log: (String, Map<String, String>) -> Unit = { what, fields ->
        scope.logAction("attendance.detail.calc", "ui.attendance", "calc $what ${course.key}", fields + ("course" to course.key))
    }
    val unit = if (course.isLab) "sessions" else "classes"
    LazyColumn(
        modifier.fillMaxSize().testTag("attendance.detail.calc"),
        contentPadding = PaddingValues(
            start = Space.lg,
            top = Space.lg,
            end = Space.lg,
            bottom = LocalContentPadding.current.calculateBottomPadding() + Space.xl,
        ),
        verticalArrangement = Arrangement.spacedBy(Space.lg),
    ) {
        item("whatif") {
            val reset = attending > 0 || missing > 0 || od != pendingOd
            val projection = remember(course, attending, missing, od) { projectAttendance(course, attending, missing, od) }
            val shown = projection.label
            val tone = if (projection.safe) tones.success else tones.danger
            val card = AppTheme.colors.card
            val fill = if (reset) tone.subtle else card
            val ink = if (reset) tone.onSubtle else MaterialTheme.colorScheme.onSurface
            val attended = course.sessionsAttended
            val counted = course.sessionsHeld
            val unposted = course.sessionsUnposted
            Column(Modifier.fillMaxWidth().background(fill, AppTheme.shapes.dialog).padding(6.dp)) {
                Column(Modifier.padding(start = Space.md, end = Space.md, top = Space.xs, bottom = Space.lg)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("What if", Modifier.weight(1f), style = MaterialTheme.typography.titleMediumEmphasized, color = ink)
                        // Always there (disabled at zero), so the card doesn't jump when it turns on.
                        Button(
                            if (reset) ({ attend = 0; skip = 0; od = pendingOd; picked = emptyList(); going = emptyList(); log("reset", emptyMap()) }) else null,
                            Modifier.testTag("attendance.detail.calc.reset"),
                            variant = ButtonVariant.Ghost,
                        ) { Text("Reset") }
                    }
                    Text(
                        "Using $attended of $counted $unit" + (if (unposted > 0) " · $unposted not posted" else "") + (if (pendingOd > 0) " · $pendingOd OD pending" else ""),
                        Modifier.testTag("attendance.detail.calc.basis"),
                        style = MaterialTheme.typography.labelLarge.nums(),
                        color = ink.copy(alpha = 0.85f),
                    )
                    Row(Modifier.padding(top = 6.dp), verticalAlignment = Alignment.Bottom) {
                        Text(
                            buildAnnotatedString {
                                append(shown)
                                withStyle(SpanStyle(fontSize = 30.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.6).sp)) { append("%") }
                            },
                            Modifier.testTag("attendance.detail.calc.result"),
                            style = MaterialTheme.typography.displayLargeEmphasized.nums(fontSize = 64.sp, lineHeight = 62.sp, letterSpacing = (-3.5).sp),
                            color = ink,
                            maxLines = 1,
                        )
                        projection.deltaLabel?.let { delta ->
                            Text(
                                delta,
                                Modifier.padding(start = Space.md, bottom = Space.sm)
                                    .background(tone.base, AppTheme.shapes.pill)
                                    .padding(horizontal = 10.dp, vertical = 3.dp)
                                    .testTag("attendance.detail.calc.delta"),
                                style = MaterialTheme.typography.labelLargeEmphasized.nums(fontWeight = FontWeight.W800),
                                color = tone.subtle,
                            )
                        }
                        Spacer(Modifier.weight(1f))
                        if (reset) {
                            Text(
                                "${projection.attended} of ${projection.total}",
                                Modifier.padding(bottom = Space.sm),
                                style = MaterialTheme.typography.titleSmallEmphasized.nums(),
                                color = ink,
                            )
                        }
                    }
                    AttendanceLine(
                        projection.percent,
                        tone.base,
                        Modifier.padding(top = Space.lg),
                        thickness = 14.dp,
                        from = if (reset) course.percent else null,
                        track = ink.copy(alpha = 0.14f),
                        halo = fill,
                    )
                }
                Column(Modifier.fillMaxWidth().background(card, AppTheme.shapes.card).padding(start = 14.dp, end = 14.dp, top = 6.dp, bottom = 14.dp)) {
                    val hairline = MaterialTheme.colorScheme.surfaceContainerHigh
                    Stepper("Attend", attend, { attend = it; log("attend", mapOf("attend" to "$it", "skip" to "$skip")) }, "attendance.detail.calc.attend", Modifier.padding(vertical = Space.sm))
                    HorizontalDivider(color = hairline)
                    Stepper("Skip", skip, { skip = it; log("skip", mapOf("attend" to "$attend", "skip" to "$it")) }, "attendance.detail.calc.skip", Modifier.padding(vertical = Space.sm))
                    // On duty already held but marked absent: VTOP turns them present when the OD posts.
                    val absences = counted - attended
                    if (absences > 0) {
                        HorizontalDivider(color = hairline)
                        Stepper("OD pending", od, { od = it; log("od", mapOf("od" to "$it")) }, "attendance.detail.calc.od", Modifier.padding(vertical = Space.sm), max = absences)
                    }
                    if (days.isNotEmpty()) {
                        HorizontalDivider(color = hairline)
                        MarkDays(days, going, picked, goingClasses, pickedClasses, calendar, { calendar = it; log("calendar", mapOf("open" to "$it")) }) { d ->
                            val next = when (d) {
                                in going -> { going = going - d; picked = picked + d; "miss" }
                                in picked -> { picked = picked - d; "none" }
                                else -> { going = going + d; "attend" }
                            }
                            log("day", mapOf("day" to formatDay(d, "yyyy-MM-dd"), "mark" to next))
                        }
                    }
                }
            }
        }
        if (plans.isNotEmpty()) item("plan") {
            val shown = target.coerceIn(0, plans.lastIndex)
            val plan = plans[shown]
            val left = plan.upcoming + plan.unposted
            val split = remember(goal, plan.attended, plan.held, left) { attendanceGoalSplit(goal, plan.attended, plan.held, left) }
            val must = split.mustAttend
            val canMiss = split.canMiss
            SectionCard(Modifier.fillMaxWidth().testTag("attendance.detail.calc.plan"), title = "To finish at $goal%", shape = AppTheme.shapes.extraLargeIncreased) {
                ConnectedChoice(
                    goals,
                    goal,
                    { g -> goal = g; log("goal", mapOf("goal" to "$g")) },
                    tag = "attendance.detail.calc.goal",
                    key = { "$it" },
                    label = { "$it%" },
                    modifier = Modifier.padding(bottom = Space.md),
                )
                if (plans.size > 1) {
                    ConnectedChoice(
                        plans.indices.toList(),
                        shown,
                        { i -> target = i; log("target", mapOf("until" to (plans[i].until ?: "end"))) },
                        tag = "attendance.detail.calc.until",
                        key = { plans[it].until ?: "end" },
                        label = { plans[it].until?.let { exam -> "Till $exam" } ?: "Semester end" },
                        modifier = Modifier.padding(bottom = Space.lg),
                    )
                }
                val tone = when {
                    must == null -> tones.danger
                    canMiss == 0 -> tones.warning
                    else -> tones.success
                }
                if (left > 0) LeftStrip(left, must ?: left, tone, Modifier.padding(bottom = Space.lg))
                val outer = AppTheme.shapes.cornerRadius(22.dp)
                val inner = AppTheme.shapes.cornerRadius(8.dp)
                Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                    PlanCount(
                        if (must == null) "–" else "$must",
                        if (must == null) "can't reach $goal%" else "must attend",
                        if (must == null) tones.danger.base else MaterialTheme.colorScheme.onSurface,
                        MaterialTheme.colorScheme.onSurfaceVariant,
                        Modifier.weight(1f).fillMaxHeight().background(MaterialTheme.colorScheme.surfaceContainer, connected(0, 2, outer, inner)).testTag("attendance.detail.calc.must"),
                    )
                    PlanCount(
                        "$canMiss",
                        "can miss",
                        tone.onSubtle,
                        tone.onSubtle,
                        Modifier.weight(1f).fillMaxHeight().background(tone.subtle, connected(1, 2, outer, inner)).testTag("attendance.detail.calc.miss"),
                    )
                }
                Row(Modifier.padding(top = Space.md), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        listOfNotNull(
                            "$left $unit left",
                            "${plan.unposted} not posted".takeIf { plan.unposted > 0 },
                            "best ${floor(plan.bestPercent).toInt()}%",
                        ).joinToString(" · "),
                        Modifier.weight(1f).testTag("attendance.detail.calc.left"),
                        style = MaterialTheme.typography.bodySmall.nums(),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (must != null && left > 0) {
                        Button(
                            { attend = must; skip = canMiss; od = 0; picked = emptyList(); going = emptyList(); log("try", mapOf("attend" to "$must", "skip" to "$canMiss", "goal" to "$goal")) },
                            Modifier.testTag("attendance.detail.calc.try"),
                            variant = ButtonVariant.Tonal,
                        ) { Text("Try it") }
                    }
                }
            }
        }
    }
}

@Composable
private fun LeftStrip(left: Int, must: Int, tone: Tone, modifier: Modifier = Modifier) {
    val outline = tone.base.copy(alpha = 0.55f)
    val radius = AppTheme.shapes.cornerRadius(6.dp)
    Canvas(modifier.fillMaxWidth().height(22.dp).testTag("attendance.detail.calc.strip")) {
        val gap = 3.dp.toPx()
        val r = CornerRadius(radius.toPx())
        val cell = (size.width - gap * (left - 1)) / left
        if (cell >= 6.dp.toPx()) {
            for (i in 0 until left) {
                val x = i * (cell + gap)
                if (i < must) {
                    drawRoundRect(tone.base, Offset(x, 0f), Size(cell, size.height), r)
                } else {
                    drawRoundRect(tone.subtle, Offset(x, 0f), Size(cell, size.height), r)
                    drawRoundRect(outline, Offset(x, 0f), Size(cell, size.height), r, style = Stroke(1.5.dp.toPx()))
                }
            }
        } else {
            val split = size.width * must / left
            drawRoundRect(tone.subtle, Offset.Zero, size, r)
            drawRoundRect(outline, Offset.Zero, size, r, style = Stroke(1.5.dp.toPx()))
            if (split > 0f) drawRoundRect(tone.base, Offset.Zero, Size(split, size.height), r)
        }
    }
}

@Composable
private fun PlanCount(value: String, label: String, color: Color, labelColor: Color, modifier: Modifier = Modifier) = Column(modifier.padding(horizontal = 14.dp, vertical = Space.md)) {
    Text(value, style = MaterialTheme.typography.headlineLargeEmphasized.nums(fontSize = 34.sp, fontWeight = FontWeight.W800, lineHeight = 36.sp), color = color)
    Text(label, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium, color = labelColor)
}

@Composable
private fun MarkDays(days: List<PlanDay>, going: List<Int>, picked: List<Int>, goingClasses: Int, pickedClasses: Int, calendar: Boolean, onCalendar: (Boolean) -> Unit, onToggle: (Int) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val classes = days.associate { it.day to it.classes }
    val tones = AppTheme.tones
    val toneOf = { d: Int -> if (d in going) tones.success else if (d in picked) tones.danger else null }
    val chip = @Composable { d: Int, label: String ->
        val tone = toneOf(d)
        ChoiceChip(
            selected = tone != null,
            onClick = { onToggle(d) },
            label = label + if ((classes[d] ?: 0) > 1) " ×${classes[d]}" else "",
            modifier = Modifier.testTag("attendance.detail.calc.day.$d"),
            icon = tone?.let { if (d in going) Lucide.Check else Lucide.X },
        )
    }
    Row(Modifier.padding(top = 10.dp, bottom = Space.sm), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(
                listOfNotNull("attending $goingClasses".takeIf { goingClasses > 0 }, "missing $pickedClasses".takeIf { pickedClasses > 0 })
                    .joinToString(", ").replaceFirstChar { it.uppercase() }.ifEmpty { "Days you'll attend or miss" },
                style = MaterialTheme.typography.titleSmall,
            )
            Text((if (calendar) "Every class day" else "Next 7 days") + " · tap to attend, again to miss", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        }
        IconAction(
            if (calendar) Lucide.ChevronUp else Lucide.CalendarDays,
            { onCalendar(!calendar) },
            if (calendar) "Week" else "Calendar",
            Modifier.testTag("attendance.detail.calc.calendar"),
            kind = IconActionKind.Tonal,
        )
    }
    val first = days.first().day
    if (calendar) {
        PlanCalendar(days.map { it.day }, "attendance.detail.calc.day", toneOf, onToggle) { d, tone ->
            val n = classes[d] ?: 0
            if (n > 1) {
                Text(
                    "×$n",
                    Modifier.align(Alignment.TopEnd).padding(top = 4.dp, end = 5.dp),
                    style = MaterialTheme.typography.labelSmall.nums(fontSize = 9.sp, fontWeight = FontWeight.Bold),
                    color = tone?.onSubtle ?: scheme.onSurfaceVariant,
                )
            }
        }
        return
    }
    LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        items(days.filter { it.day < first + 7 }, key = { it.day }) { d -> chip(d.day, formatDay(d.day, "EEE d")) }
    }
    val later = (going + picked).filter { it >= first + 7 }.sorted()
    if (later.isNotEmpty()) {
        FlowRow(Modifier.padding(top = Space.sm), horizontalArrangement = Arrangement.spacedBy(6.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            Text("Also marked later:", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
            for (d in later) chip(d, formatDay(d, "EEE d MMM"))
        }
    }
}
