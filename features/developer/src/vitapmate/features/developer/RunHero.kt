package vitapmate.features.developer

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.KeyRound
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Mail
import vitapmate.core.Run
import vitapmate.core.StepState
import vitapmate.data.OtpPrompt
import vitapmate.observability.logAction
import vitapmate.ui.AppTheme
import vitapmate.ui.Corners
import vitapmate.ui.nums
import vitapmate.ui.rememberNow

/** The run going on now, or waiting for the OTP, pinned above the list; opens like a card. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun LiveRunHero(run: Run, onEnterCode: () -> Unit, modifier: Modifier = Modifier) {
    var open by rememberSaveable(run.id) { mutableStateOf(false) }
    val now by rememberNow(1_000)
    val scope = rememberCoroutineScope()
    val tones = AppTheme.tones
    val scheme = MaterialTheme.colorScheme
    val waiting = run.waiting
    val prompt by OtpPrompt.challenge.collectAsState()
    val steps = run.realSteps()
    val sub = if (waiting) {
        steps.lastOrNull()?.reason ?: "Check your mail for the code"
    } else {
        val current = run.steps.lastOrNull { it.state == StepState.RUNNING }
        val done = steps.count { it.state == StepState.DONE || it.state == StepState.CACHED }
        listOfNotNull(current?.let { it.reason ?: it.label }, "$done of ${steps.size} done".takeIf { steps.size > 1 }).joinToString(" · ")
    }
    Surface(
        { open = !open },
        modifier.fillMaxWidth().testTag("activity.live"),
        shape = Corners.card,
        color = if (waiting) scheme.surfaceContainerHigh else tones.accentTone.subtle,
        contentColor = if (waiting) scheme.onSurface else tones.accentTone.onSubtle,
    ) {
        Column(
            Modifier.spinningCookie(if (waiting) scheme.onSurface.copy(alpha = 0.05f) else tones.accent.copy(alpha = 0.1f))
                .animateContentSize(MaterialTheme.motionScheme.fastSpatialSpec())
                .padding(start = 14.dp, end = 16.dp, top = 14.dp, bottom = 14.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                if (waiting) {
                    Box(Modifier.size(42.dp).background(scheme.primaryContainer, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
                        Icon(Lucide.Mail, null, Modifier.size(19.dp), tint = scheme.onPrimaryContainer)
                    }
                } else LoadingIndicator(Modifier.size(42.dp))
                Column(Modifier.weight(1f)) {
                    Text(if (waiting) "Waiting for the OTP" else "Running now", Modifier.alpha(0.85f), style = MaterialTheme.typography.labelMedium)
                    Text(run.title, style = MaterialTheme.typography.titleLargeEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Text(clockText(now - run.startT), Modifier.align(Alignment.Top), style = MaterialTheme.typography.titleSmallEmphasized.nums())
            }
            if (sub.isNotEmpty()) Text(sub, Modifier.padding(top = 6.dp).alpha(0.85f), style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
            HeroTrack(run, now, Modifier.padding(top = 12.dp))
            if (waiting && prompt != null) {
                Button(
                    {
                        scope.logAction("activity.enter_code", "ui.activity", "otp reopened")
                        onEnterCode()
                    },
                    Modifier.padding(top = 12.dp).height(40.dp).testTag("activity.otp"),
                    contentPadding = PaddingValues(horizontal = 16.dp),
                ) {
                    Icon(Lucide.KeyRound, null, Modifier.size(16.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("Enter code", style = MaterialTheme.typography.labelLarge)
                }
            }
            AnimatedVisibility(
                open,
                enter = expandVertically(MaterialTheme.motionScheme.fastSpatialSpec()) + fadeIn(MaterialTheme.motionScheme.fastEffectsSpec()),
                exit = shrinkVertically(MaterialTheme.motionScheme.fastSpatialSpec()) + fadeOut(MaterialTheme.motionScheme.fastEffectsSpec()),
            ) {
                RunDetails(run, now, scheme.surface.copy(alpha = 0.55f))
            }
        }
    }
}

/** One segment per step sized by its time; a faint slot for what follows the OTP. */
@Composable
private fun HeroTrack(run: Run, now: Long, modifier: Modifier) {
    val steps = run.realSteps()
    if (steps.isEmpty()) return
    val total = run.spanOf(now).second.coerceAtLeast(1)
    val ghost = LocalContentColor.current.copy(alpha = 0.12f)
    Row(modifier.fillMaxWidth().height(8.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
        steps.forEach { step ->
            Box(Modifier.weight(maxOf(step.msOf(now).toFloat(), total * 0.12f).coerceAtLeast(1f)).fillMaxHeight().stepFill(step.state, Corners.tight))
        }
        if (run.waiting) Box(Modifier.weight(total * 0.25f).fillMaxHeight().background(ghost, Corners.tight))
    }
}

/** HeroCookie's faint cookie, turning slowly; read at draw time, so it never recomposes. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Modifier.spinningCookie(color: Color): Modifier {
    val shape = MaterialShapes.Cookie9Sided.toShape()
    val turn = rememberInfiniteTransition(label = "cookie").animateFloat(0f, 360f, infiniteRepeatable(tween(26_000, easing = LinearEasing)), label = "cookie-turn")
    return drawWithCache {
        val side = 200.dp.toPx()
        val outline = shape.createOutline(Size(side, side), layoutDirection, this)
        val left = if (layoutDirection == LayoutDirection.Ltr) size.width - side + 64.dp.toPx() else -64.dp.toPx()
        onDrawBehind {
            translate(left, -78.dp.toPx()) { rotate(turn.value, Offset(side / 2, side / 2)) { drawOutline(outline, color) } }
        }
    }
}
