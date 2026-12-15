package vitapmate.features.attendance

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import androidx.graphics.shapes.Morph
import androidx.graphics.shapes.RoundedPolygon
import com.composables.icons.lucide.Ban
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Lucide
import vitapmate.core.AttendanceCourse
import vitapmate.core.AttendancePlan
import vitapmate.core.projectAttendance
import vitapmate.ui.AppTheme
import vitapmate.ui.KindChip
import vitapmate.ui.RollingText
import vitapmate.ui.flashOnChange
import vitapmate.ui.SectionCard
import vitapmate.ui.Space
import vitapmate.ui.ThemeBadge
import vitapmate.ui.Tone
import vitapmate.ui.nums
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.EXPRESSIVE_ID
import vitapmate.ui.tappable

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun CourseCard(
    course: AttendanceCourse,
    plan: AttendancePlan?,
    insights: Boolean,
    showSkipAdvice: Boolean,
    pendingOd: Int = 0,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val standing = when {
        insights -> course.standing
        course.debarred -> Standing.Debarred
        course.total == 0 -> Standing.NoClasses
        else -> Standing.Safe
    }
    val tone = when {
        insights -> standing.tone()
        course.debarred -> AppTheme.tones.danger
        course.total == 0 -> Standing.NoClasses.tone()
        else -> AppTheme.tones.accentTone
    }
    val danger = course.debarred
    // The chip is what VTOP's count allows right now; the outlook counts till the exam or the end.
    // With no classes left this semester there is nothing to skip or attend, so no chip.
    val advice = if (insights && plan?.semesterOver != true) course.advice(showSkipAdvice) else null
    val name = course.name.ifBlank { course.code }
    val attended = if (insights) course.sessionsAttended else course.attended
    val held = if (insights) course.sessionsHeld else course.total
    // The plan also counts classes held since VTOP's last update; VTOP's own gap until it loads.
    val unposted = if (insights) plan?.unposted ?: course.sessionsUnposted else 0
    val confirmedLabel = if (insights) course.percentLabel else course.reportedPercentLabel
    // The badge always headlines VTOP's confirmed figure; while OD is
    // pending the note under the course code shows the calculated with-OD
    // figure inline. Standing, tone, advice and debar stay on confirmed
    // data only.
    val withOd = if (pendingOd > 0) remember(course, pendingOd) { projectAttendance(course, 0, 0, pendingOd) } else null
    val percentLabel = confirmedLabel
    val barPercent = if (insights) course.percent else (course.reportedPercent ?: 0.0)
    val debarLine = if (insights) course.debarLine else course.verbatimDebar
    val shape = AppTheme.shapes.extraLargeIncreased
    SectionCard(
        modifier.fillMaxWidth()
            .flashOnChange(attended to held, shape, tone.base)
            .tappable(onClick, name, Role.Button, pressedScale = 0.98f)
            .testTag("attendance.course.${course.key}")
            .semantics {
                contentDescription = listOfNotNull(
                    name,
                    if (course.total == 0) "no classes yet".takeIf { unposted == 0 } else "$percentLabel, $attended of $held attended",
                    withOd?.let { odPendingNote(pendingOd, "${it.label}%") }.takeIf { pendingOd > 0 },
                    "$unposted not posted".takeIf { unposted > 0 },
                    debarLine,
                    advice,
                ).joinToString(", ")
            },
        shape = shape,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(Space.md), verticalAlignment = Alignment.CenterVertically) {
            StandingBadge(standing, percentLabel, tone)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
                Text(name, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Row(horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalAlignment = Alignment.CenterVertically) {
                    KindChip(course.isLab)
                    Text(course.code, style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant, maxLines = 1)
                }
                if (pendingOd > 0 && withOd != null) Text(
                    odPendingNote(pendingOd, "${withOd.label}%"),
                    Modifier.testTag("attendance.course.${course.key}.od.pending"),
                    style = MaterialTheme.typography.labelMedium.nums(),
                    fontWeight = FontWeight.SemiBold,
                    color = tone.onSubtle,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        AttendanceLine(barPercent, tone.base, Modifier.padding(top = Space.md, bottom = Space.sm), showThreshold = insights)
        Row(verticalAlignment = Alignment.CenterVertically) {
            val countStyle = MaterialTheme.typography.bodyMedium.nums()
            if (course.total == 0) {
                Text(if (unposted > 0) "$unposted not posted" else "No classes yet", Modifier.weight(1f), style = countStyle, color = scheme.onSurfaceVariant)
            } else {
                Row(Modifier.weight(1f)) {
                    RollingText("$attended", style = countStyle.copy(fontWeight = FontWeight.Bold), color = scheme.onSurface)
                    RollingText("/$held", style = countStyle, color = scheme.onSurfaceVariant)
                    // Held but not posted yet: beside the count it belongs with, not in the outlook.
                    val rest = "${if (insights && course.isLab) " sessions" else ""}${if (unposted > 0) " · $unposted not posted" else ""}"
                    if (rest.isNotEmpty()) Text(rest, style = countStyle, color = scheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            if (danger && (insights || !debarLine.equals("Debarred", ignoreCase = true))) AdvicePill("Debarred", tone, solid = true)
            // "Don't skip" on a safe course is a nudge, not an alarm: only the chip goes neutral.
            else advice?.let { AdvicePill(it, if (standing == Standing.Edge) Standing.NoClasses.tone() else tone) }
        }
        debarLine?.let {
            Row(
                Modifier.padding(top = Space.md).fillMaxWidth().background(tone.subtle, AppTheme.shapes.tile).padding(horizontal = Space.md, vertical = 9.dp),
                horizontalArrangement = Arrangement.spacedBy(Space.sm),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(if (course.debarred) Lucide.Ban else Lucide.Info, null, Modifier.size(16.dp), tint = tone.base)
                Text(it, style = MaterialTheme.typography.labelLarge.nums(), color = tone.onSubtle, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        if (insights) plan?.let { OutlookLine(course, it, showSkipAdvice, tone, Modifier.padding(top = Space.md)) }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AdvicePill(label: String, tone: Tone, solid: Boolean = false) {
    val ink = if (solid) AppTheme.colors.card else tone.onSubtle
    Row(
        Modifier.background(if (solid) tone.base else tone.subtle, AppTheme.shapes.pill).padding(horizontal = Space.md, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (solid) {
            Icon(Lucide.Ban, null, Modifier.size(14.dp), tint = ink)
            Spacer(Modifier.width(Space.xs))
        }
        Text(label, style = MaterialTheme.typography.labelLargeEmphasized.nums(), color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

private class BadgeLatch(val polygon: RoundedPolygon, val label: String, val solid: Boolean) {
    var animated = false
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun StandingBadge(standing: Standing, label: String, tone: Tone) {
    val solid = standing == Standing.Debarred
    val targetFill = if (solid) tone.base else tone.subtle
    val targetInk = if (solid) AppTheme.colors.card else tone.onSubtle
    val design = AppTheme.design
    if (design.surface.id != EXPRESSIVE_ID) {
        val fill by animateColorAsState(targetFill, MaterialTheme.motionScheme.slowEffectsSpec())
        val ink by animateColorAsState(targetInk, MaterialTheme.motionScheme.slowEffectsSpec())
        val variant = when (standing) {
            Standing.Safe -> 0
            Standing.Edge -> 1
            Standing.Below, Standing.Debarred -> 2
            Standing.NoClasses -> 3
        }
        ThemeBadge(BadgeRole.Status, fill, Modifier.size(62.dp), variant = variant) {
            val style = MaterialTheme.typography.titleLargeEmphasized.nums(
                fontSize = if (label.length > 3) 16.sp else 19.sp,
                fontWeight = FontWeight.W800,
                letterSpacing = (-0.5).sp,
            )
            RollingText(label, style = style, color = ink)
        }
        return
    }
    val polygon = when (standing) {
        Standing.Safe -> MaterialShapes.Cookie9Sided
        Standing.Edge -> MaterialShapes.Sunny
        Standing.Below, Standing.Debarred -> MaterialShapes.Burst
        Standing.NoClasses -> MaterialShapes.Circle
    }
    val latch = remember { BadgeLatch(polygon, label, solid) }
    if (polygon != latch.polygon || label != latch.label || solid != latch.solid) latch.animated = true
    val fill: Color
    val ink: Color
    val badgeModifier: Modifier
    if (!latch.animated) {
        fill = targetFill
        ink = targetInk
        badgeModifier = Modifier.size(62.dp).drawWithCache {
            val path = polygon.toComposePath().apply {
                transform(Matrix().apply { scale(size.width, size.height) })
                translate(size.center - getBounds().center)
            }
            onDrawBehind { drawPath(path, fill) }
        }
    } else {
        var morph by remember { mutableStateOf(Morph(latch.polygon, latch.polygon)) }
        var shown by remember { mutableStateOf(latch.polygon) }
        val progress = remember { Animatable(1f) }
        val spec = MaterialTheme.motionScheme.slowSpatialSpec<Float>()
        LaunchedEffect(polygon) {
            if (polygon == shown) return@LaunchedEffect
            morph = Morph(shown, polygon)
            shown = polygon
            progress.snapTo(0f)
            progress.animateTo(1f, spec)
        }
        val turn = remember { Animatable(0f) }
        val lastLabel = remember { arrayOf(latch.label) }
        LaunchedEffect(label) {
            if (label == lastLabel[0]) return@LaunchedEffect
            lastLabel[0] = label
            if (polygon != MaterialShapes.Cookie9Sided) return@LaunchedEffect
            turn.snapTo(-COOKIE_LOBE)
            turn.animateTo(0f, spec)
        }
        fill = animateColorAsState(targetFill, MaterialTheme.motionScheme.slowEffectsSpec()).value
        ink = animateColorAsState(targetInk, MaterialTheme.motionScheme.slowEffectsSpec()).value
        badgeModifier = Modifier.size(62.dp).drawWithCache {
            val path = Path()
            val scale = Matrix().apply { scale(size.width, size.height) }
            onDrawBehind {
                morph.toComposePath(progress.value.coerceIn(0f, 1f), path)
                path.transform(scale)
                path.translate(size.center - path.getBounds().center)
                rotate(turn.value) { drawPath(path, fill) }
            }
        }
    }
    Box(badgeModifier, Alignment.Center) {
        val style = MaterialTheme.typography.titleLargeEmphasized.nums(fontSize = if (label.length > 3) 16.sp else 19.sp, fontWeight = FontWeight.W800, letterSpacing = (-0.5).sp)
        RollingText(label, style = style, color = ink)
    }
}

/** One lobe of [MaterialShapes.Cookie9Sided]: turning by it lands on the same outline. */
private const val COOKIE_LOBE = 360f / 9

private fun RoundedPolygon.toComposePath(path: Path = Path()): Path {
    path.rewind()
    val cubics = this.cubics
    if (cubics.isNotEmpty()) {
        path.moveTo(cubics[0].anchor0X, cubics[0].anchor0Y)
        for (i in cubics.indices) {
            val c = cubics[i]
            path.cubicTo(c.control0X, c.control0Y, c.control1X, c.control1Y, c.anchor1X, c.anchor1Y)
        }
        path.close()
    }
    return path
}

private fun Morph.toComposePath(progress: Float, path: Path = Path()): Path {
    path.rewind()
    var first = true
    forEachCubic(progress) { cubic ->
        if (first) {
            path.moveTo(cubic.anchor0X, cubic.anchor0Y)
            first = false
        }
        path.cubicTo(
            cubic.control0X,
            cubic.control0Y,
            cubic.control1X,
            cubic.control1Y,
            cubic.anchor1X,
            cubic.anchor1Y,
        )
    }
    if (!first) path.close()
    return path
}

/**
 * OD-pending marks to show for a course on surfaces without class history
 * (the attendance list). Capped at the sessions VTOP still counts absent, so
 * a mark whose OD already posted into the summary can never push the
 * calculated figure past 100% or count a class twice before the detail screen's
 * reconcile clears it.
 */
internal fun cappedPendingOd(marks: Int, sessionsAttended: Int, sessionsHeld: Int): Int =
    marks.coerceIn(0, (sessionsHeld - sessionsAttended).coerceAtLeast(0))

/** Inline note under VTOP's headline: pending count plus the calculated with-OD figure. */
internal fun odPendingNote(pendingOd: Int, withOdLabel: String): String =
    "$pendingOd OD pending · $withOdLabel with OD"
