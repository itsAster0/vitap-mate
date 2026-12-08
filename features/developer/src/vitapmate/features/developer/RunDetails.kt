package vitapmate.features.developer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Bot
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Pointer
import com.composables.icons.lucide.SquareActivity
import com.composables.icons.lucide.Timer
import com.composables.icons.lucide.TriangleAlert
import vitapmate.core.DataSource
import vitapmate.core.PageHit
import vitapmate.core.Run
import vitapmate.core.RunKind
import vitapmate.core.RunStep
import vitapmate.core.StepState
import vitapmate.data.LocalInspector
import vitapmate.data.minuteOf
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ButtonVariant
import vitapmate.ui.StatusChip
import vitapmate.ui.clock
import vitapmate.ui.durationText
import vitapmate.ui.is24Hour
import vitapmate.ui.neutralTone
import vitapmate.ui.nums

/**
 * An open run: how it started and came, then a waterfall with every step on the run's one time
 * axis, its reason and the pages it fetched (each with a latency bar), and the Inspector link.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun RunDetails(run: Run, now: Long, background: Color) {
    val inspector = LocalInspector.current
    val scheme = MaterialTheme.colorScheme
    val (from, total) = run.spanOf(now)
    val maxHit = maxOf(300L, run.steps.maxOfOrNull { s -> s.pages.maxOfOrNull { it.ms ?: 0 } ?: 0 } ?: 0)
    Column(Modifier.padding(top = 12.dp).fillMaxWidth().background(background, AppTheme.shapes.inset).padding(start = 12.dp, end = 12.dp, top = 12.dp, bottom = 10.dp)) {
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            StatusChip(triggerText(run.trigger), neutralTone, icon = if (run.kind == RunKind.BACKGROUND) Lucide.Bot else Lucide.Pointer)
            run.route?.let {
                val tone = if (run.source == DataSource.VITIAN) AppTheme.tones.accentTone else neutralTone
                StatusChip(it, tone, Modifier.testTag("route.chip"), icon = routeIcon(run.routeKind, run.source))
            }
            StatusChip(clock(minuteOf(run.startT), is24Hour()), neutralTone, icon = Lucide.Clock)
            if (!run.running && !run.waiting) StatusChip(durationText(total), neutralTone, icon = Lucide.Timer)
        }
        run.fallback?.let {
            val warning = AppTheme.tones.warning
            Row(
                Modifier.padding(top = 10.dp).fillMaxWidth().background(warning.subtle, AppTheme.shapes.chip).padding(horizontal = 10.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(Lucide.TriangleAlert, null, Modifier.size(15.dp), tint = warning.base)
                Text(it, style = MaterialTheme.typography.labelMedium, color = warning.onSubtle)
            }
        }
        Column(Modifier.padding(top = 6.dp)) {
            run.steps.forEach { step -> StepRow(step, now, from, total, maxHit) }
        }
        Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            val pages = run.steps.sumOf { it.pages.size }
            Text(
                "$pages page${if (pages == 1) "" else "s"} · ${durationText(total)}",
                Modifier.weight(1f),
                style = MaterialTheme.typography.labelSmall.nums(),
                color = scheme.onSurfaceVariant,
            )
            Button(
                { inspector.open(run.id) },
                Modifier.height(36.dp).testTag("activity.log"),
                variant = ButtonVariant.Tonal,
                size = ButtonSize.Sm,
                prefix = Lucide.SquareActivity,
            ) {
                Text("Details", style = MaterialTheme.typography.labelLarge)
            }
        }
    }
}

@Composable
private fun StepRow(step: RunStep, now: Long, from: Long, total: Long, maxHit: Long) {
    val scheme = MaterialTheme.colorScheme
    val failed = step.state == StepState.FAILED
    Column(Modifier.padding(vertical = 6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Dot(stepColor(step.state), step.state == StepState.RUNNING)
            Spacer(Modifier.width(8.dp))
            Text(step.label + if (step.count > 1u) " ×${step.count}" else "", Modifier.weight(1f), style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.width(8.dp))
            Text(
                if (step.state == StepState.WAITING_OTP && step.endT == null) "…" else durationText(step.msOf(now)),
                style = MaterialTheme.typography.labelSmall.nums(),
                color = scheme.onSurfaceVariant,
            )
        }
        StepBar(step, now, from, total)
        whyOf(step)?.let {
            Text(it, Modifier.padding(start = 15.dp, top = 3.dp), style = MaterialTheme.typography.labelSmall, color = if (failed) AppTheme.tones.danger.base else scheme.onSurfaceVariant)
        }
        foldHits(step.pages).forEach { HitRow(it, maxHit) }
    }
}

/** The step's place on the run's axis: where it started, how long it took. */
@Composable
private fun StepBar(step: RunStep, now: Long, from: Long, total: Long) {
    val track = MaterialTheme.colorScheme.surfaceContainerHigh
    val color = stepColor(step.state)
    val phase = if (step.state == StepState.RUNNING) rememberStripePhase() else null
    val axis = total.coerceAtLeast(1).toFloat()
    val start = ((step.startT - from) / axis).coerceIn(0f, 1f)
    val length = (step.msOf(now) / axis).coerceIn(0f, 1f)
    Box(
        Modifier.padding(start = 15.dp, top = 6.dp, bottom = 2.dp).fillMaxWidth().height(6.dp).drawBehind {
            val r = CornerRadius(size.height / 2)
            drawRoundRect(track, cornerRadius = r)
            val w = maxOf(4.dp.toPx(), length * size.width).coerceAtMost(size.width)
            val x = (start * size.width).coerceAtMost(size.width - w)
            val at = Offset(x, 0f)
            val box = Size(w, size.height)
            if (phase != null) drawRoundRect(stripes(color, phase.value), at, box, r)
            else drawRoundRect(if (step.state == StepState.WAITING_OTP) color.copy(alpha = 0.5f) else color, at, box, r)
        },
    )
}

private fun whyOf(step: RunStep): String? = when (step.state) {
    StepState.CACHED -> "Shown from saved data on your phone"
    StepState.WAITING_OTP -> step.reason ?: "Waiting for the OTP"
    else -> step.reason
}

/** Hits of one page in a row (5 class histories) as one row: how many, and their mean time. */
private class Hits(val name: String, val status: String, val ok: Boolean, val ms: MutableList<Long>)

private fun foldHits(pages: List<PageHit>): List<Hits> {
    val rows = mutableListOf<Hits>()
    for (hit in pages) {
        val last = rows.lastOrNull()
        val ms = listOfNotNull(hit.ms)
        if (last != null && last.name == hit.name && last.ok && hit.ok) last.ms += ms
        else rows += Hits(hit.name, hit.status, hit.ok, ms.toMutableList())
    }
    return rows
}

@Composable
private fun HitRow(hits: Hits, maxHit: Long) {
    val scheme = MaterialTheme.colorScheme
    val danger = AppTheme.tones.danger.base
    val bad = !hits.ok
    val n = hits.ms.size
    val avg = if (n == 0) null else hits.ms.sum() / n
    Row(Modifier.padding(start = 15.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            buildAnnotatedString {
                if (bad) withStyle(SpanStyle(color = danger, fontWeight = FontWeight.SemiBold)) { append(hits.status + " ") }
                append(hits.name)
                if (n > 1) append(" ×$n")
            },
            Modifier.weight(1f),
            style = MaterialTheme.typography.labelSmall.nums(),
            color = scheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        val fill = if (bad) danger else scheme.onSurfaceVariant.copy(alpha = 0.7f)
        val share = ((avg ?: 0).toFloat() / maxHit).coerceIn(0.06f, 1f)
        Box(Modifier.width(54.dp).height(4.dp).background(scheme.surfaceContainerHigh, AppTheme.shapes.pill)) {
            Box(Modifier.fillMaxWidth(share).fillMaxHeight().background(fill, AppTheme.shapes.pill))
        }
        Text(
            avg?.let { (if (n > 1) "avg " else "") + durationText(it) }.orEmpty(),
            Modifier.width(64.dp),
            style = MaterialTheme.typography.labelSmall.nums(),
            color = scheme.onSurfaceVariant,
            textAlign = TextAlign.End,
            maxLines = 1,
        )
    }
}
