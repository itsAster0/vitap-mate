package vitapmate.features.developer

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.CircleMinus
import com.composables.icons.lucide.History
import com.composables.icons.lucide.Leaf
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Mail
import com.composables.icons.lucide.X
import com.composables.icons.lucide.Zap
import vitapmate.core.Run
import vitapmate.core.RunStep
import vitapmate.core.RunTrigger
import vitapmate.core.StepState
import vitapmate.data.minuteOf
import vitapmate.ui.AppTheme
import vitapmate.ui.StatusChip
import vitapmate.ui.Tone
import vitapmate.ui.clock
import vitapmate.ui.is24Hour
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.rememberNow

/** Two lines: glyph, title and time; then the step-time track, what came of it and the route. */
@Composable
internal fun RunCard(run: Run, container: Color, shape: Shape, modifier: Modifier) {
    var open by rememberSaveable(run.id) { mutableStateOf(false) }
    val now by rememberNow(if (run.running) 1_000 else 30_000)
    val scheme = MaterialTheme.colorScheme
    Surface(
        { open = !open },
        modifier.fillMaxWidth().testTag("activity.${run.id}"),
        shape = shape,
        color = if (run.running) AppTheme.tones.accentTone.subtle else container,
    ) {
        Column(Modifier.animateContentSize(MaterialTheme.motionScheme.fastSpatialSpec()).padding(start = 12.dp, end = 14.dp, top = 12.dp, bottom = 12.dp)) {
            // Routine runs step back so fetches and failures stand out.
            Row(Modifier.alpha(if (run.quiet && !open) 0.7f else 1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                RunGlyph(run)
                Column(Modifier.weight(1f)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(run.title, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(whenText(run.startT, now), style = MaterialTheme.typography.labelSmall.nums(), color = scheme.onSurfaceVariant, maxLines = 1)
                    }
                    Row(Modifier.padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        MiniTrack(run, now)
                        val (text, color) = summaryOf(run, now)
                        Text(text, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall.nums(), color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        RouteGlyph(run.route, run.fallback, container)
                    }
                }
            }
            AnimatedVisibility(
                open,
                enter = expandVertically(MaterialTheme.motionScheme.fastSpatialSpec()) + fadeIn(MaterialTheme.motionScheme.fastEffectsSpec()),
                exit = shrinkVertically(MaterialTheme.motionScheme.fastSpatialSpec()) + fadeOut(MaterialTheme.motionScheme.fastEffectsSpec()),
            ) {
                RunDetails(run, now, scheme.surfaceContainerHighest)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun RunGlyph(run: Run) {
    val pop = MaterialTheme.motionScheme.fastSpatialSpec<Float>()
    val fade = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
    AnimatedContent(
        run.running,
        transitionSpec = { (scaleIn(pop) + fadeIn(fade)) togetherWith (scaleOut(pop) + fadeOut(fade)) },
        label = "run-glyph",
    ) { running ->
        if (running) LoadingIndicator(Modifier.size(38.dp))
        else {
            val look = lookOf(run)
            Box(Modifier.size(38.dp).background(look.tone.subtle, if (look.cookie) MaterialShapes.Cookie9Sided.toShape() else CircleShape), Alignment.Center) {
                Icon(look.icon, null, Modifier.size(18.dp), tint = if (look.cookie) look.tone.base else look.tone.onSubtle)
            }
        }
    }
}

private class Look(val icon: ImageVector, val tone: Tone, val cookie: Boolean)

@Composable
private fun lookOf(run: Run): Look {
    val tones = AppTheme.tones
    return when {
        run.failed -> Look(Lucide.X, tones.danger, cookie = true)
        run.waiting -> Look(Lucide.Mail, tones.accentTone, cookie = true)
        run.steps.all { it.state == StepState.SKIPPED } -> Look(Lucide.CircleMinus, neutralTone, cookie = false)
        run.steps.all { it.state == StepState.CACHED } -> Look(Lucide.History, neutralTone, cookie = false)
        run.quiet -> Look(Lucide.Check, neutralTone, cookie = false)
        else -> Look(Lucide.Check, tones.success, cookie = true)
    }
}

/** A 56 dp track, one segment per step sized by its time (a floor keeps short ones visible). */
@Composable
private fun MiniTrack(run: Run, now: Long) {
    val steps = run.realSteps()
    if (steps.isEmpty() || steps.all { it.state == StepState.CACHED || it.state == StepState.SKIPPED }) return
    val total = run.spanOf(now).second.coerceAtLeast(1)
    Row(Modifier.width(56.dp).height(6.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        steps.forEach { step ->
            Box(Modifier.weight(maxOf(step.msOf(now).toFloat(), total * 0.12f).coerceAtLeast(1f)).fillMaxHeight().stepFill(step.state, CircleShape))
        }
    }
}

/** Zap for Direct, leaf for Data saver; a warning dot after the run fell back. */
@Composable
private fun RouteGlyph(route: String?, fallback: String?, ring: Color) {
    if (route == null && fallback == null) return
    val label = listOfNotNull(route, fallback).joinToString(". ")
    Box(Modifier.size(20.dp).testTag("route.chip"), Alignment.Center) {
        Icon(routeIcon(route), label, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        if (fallback != null) {
            Box(Modifier.align(Alignment.TopEnd).size(8.dp).background(ring, CircleShape).padding(1.dp).background(AppTheme.tones.warning.base, CircleShape))
        }
    }
}

internal fun routeIcon(route: String?): ImageVector = if (route == "Data saver") Lucide.Leaf else Lucide.Zap

/** The Inspector's flow page: the route as a chip and the fallback beside it. */
@Composable
internal fun RouteLine(route: String?, fallback: String?, modifier: Modifier = Modifier) {
    if (route == null && fallback == null) return
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        route?.let { StatusChip(it, neutralTone, Modifier.testTag("route.chip"), icon = routeIcon(it)) }
        fallback?.let { Text(it, style = MaterialTheme.typography.labelSmall, color = AppTheme.tones.warning.base, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }
}

/** What came of a run in a few words, and its colour: danger on failure, success on news. */
@Composable
private fun summaryOf(run: Run, now: Long): Pair<String, Color> {
    val tones = AppTheme.tones
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val last = run.steps.lastOrNull()
    val routine = run.steps.all { it.state == StepState.CACHED || it.state == StepState.SKIPPED }
    return when {
        last == null -> "" to muted
        run.failed -> (last.reason ?: "Didn't finish") to tones.danger.base
        run.waiting -> (last.reason ?: "Waiting for the OTP") to muted
        run.steps.all { it.state == StepState.SKIPPED } -> (last.reason?.let { "Skipped · $it" } ?: "Skipped") to muted
        routine && !run.running -> "Loaded from phone" to muted
        last.state == StepState.DONE && last.label.endsWith("notified") -> last.label to tones.success.base
        run.quiet -> last.label to muted
        else -> {
            val n = run.realSteps().size
            "$n step${if (n == 1) "" else "s"} · ${duration(run.spanOf(now).second)}" to muted
        }
    }
}

/** Steps with time on the axis: not the zero-length "2 changes notified" note a sync ends with. */
internal fun Run.realSteps(): List<RunStep> = steps.filterNot { it.state == StepState.DONE && it.pages.isEmpty() && it.endT == it.startT }

internal fun RunStep.msOf(now: Long): Long = ((endT ?: now) - startT).coerceAtLeast(0)

/** The run's time axis: its first step's start and how long until its last one ended (or now). */
internal fun Run.spanOf(now: Long): Pair<Long, Long> {
    val from = minOf(startT, steps.minOfOrNull { it.startT } ?: startT)
    val to = maxOf(endT ?: now, steps.maxOfOrNull { it.endT ?: now } ?: from)
    return from to (to - from).coerceAtLeast(0)
}

@Composable
internal fun stepColor(state: StepState): Color {
    val tones = AppTheme.tones
    return when (state) {
        StepState.DONE -> tones.success.base
        StepState.RUNNING -> tones.accent
        StepState.FAILED -> tones.danger.base
        // Waiting for the OTP is part of signing in: neutral, like a skipped or cached step.
        StepState.WAITING_OTP, StepState.SKIPPED, StepState.CACHED -> MaterialTheme.colorScheme.outline
    }
}

/** A step's colour as a fill: stripes moving while it runs, a soft pulse while it waits. */
@Composable
internal fun Modifier.stepFill(state: StepState, shape: Shape): Modifier {
    val color = stepColor(state)
    return when (state) {
        StepState.RUNNING -> {
            val phase = rememberStripePhase()
            clip(shape).drawBehind { drawRect(stripes(color, phase.value)) }
        }
        StepState.WAITING_OTP -> {
            val alpha = rememberInfiniteTransition(label = "wait").animateFloat(0.6f, 0.25f, infiniteRepeatable(tween(700), RepeatMode.Reverse), label = "wait-alpha")
            clip(shape).drawBehind { drawRect(color.copy(alpha = alpha.value)) }
        }
        else -> background(color, shape)
    }
}

@Composable
internal fun rememberStripePhase(): State<Float> =
    rememberInfiniteTransition(label = "stripes").animateFloat(0f, 1f, infiniteRepeatable(tween(1_000, easing = LinearEasing)), label = "stripe-phase")

/** 45° stripes of [color] and its half, shifted by [phase] (0..1, one period). */
internal fun DrawScope.stripes(color: Color, phase: Float): Brush {
    val p = 5.dp.toPx()
    val o = phase * 2 * p
    val soft = color.copy(alpha = color.alpha * 0.5f)
    return Brush.linearGradient(
        0f to color, 0.5f to color, 0.5f to soft, 1f to soft,
        start = Offset(o, 0f),
        end = Offset(o + p, p),
        tileMode = TileMode.Repeated,
    )
}

@Composable
internal fun Dot(color: Color, running: Boolean, modifier: Modifier = Modifier) {
    val alpha = if (running) {
        rememberInfiniteTransition(label = "dot").animateFloat(1f, 0.3f, infiniteRepeatable(tween(700), RepeatMode.Reverse), label = "dot-alpha")
    } else null
    Box(modifier.size(7.dp).drawBehind { drawCircle(color.copy(alpha = alpha?.value ?: 1f)) })
}

internal fun triggerText(trigger: RunTrigger) = when (trigger) {
    RunTrigger.OPENED -> "Opened"
    RunTrigger.PULLED -> "Pulled"
    RunTrigger.RETRIED -> "Retried"
    RunTrigger.AUTOMATIC -> "Auto"
    RunTrigger.RETURNED -> "Resumed"
    RunTrigger.AFTER_OTP -> "After OTP"
    RunTrigger.SIGNED_IN -> "Signed in"
    RunTrigger.TAPPED -> "Tapped"
}

@Composable
private fun whenText(t: Long, now: Long): String {
    val ms = now - t
    return when {
        ms < 60_000 -> "now"
        ms < 3_600_000 -> "${ms / 60_000} min"
        else -> clock(minuteOf(t), is24Hour())
    }
}

internal fun duration(ms: Long): String = when {
    ms < 0 -> "0 ms"
    ms < 1_000 -> "$ms ms"
    ms < 60_000 -> "%.1f s".format(ms / 1000.0)
    else -> "${ms / 60_000}m ${ms % 60_000 / 1000}s"
}

/** A live clock: "0:42", "12:05". */
internal fun clockText(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return "${s / 60}:${(s % 60).toString().padStart(2, '0')}"
}
