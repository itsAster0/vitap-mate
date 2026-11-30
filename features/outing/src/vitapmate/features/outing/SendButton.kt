package vitapmate.features.outing

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import kotlin.math.PI
import kotlin.math.sin
import kotlinx.coroutines.launch
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.Motion

/**
 * Review, then the send's progress in place. While VTOP answers the button closes into a circle
 * around the morphing loader; on VTOP's yes ([ApplyPhase.Sent]) it turns green, draws a check and
 * rings once; on a refusal or failure it shakes in the danger colour and opens back into the
 * button, the reason showing above. Nothing claims success before VTOP confirms.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SendButton(phase: ApplyPhase, onReview: () -> Unit, modifier: Modifier = Modifier) {
    val tones = AppTheme.tones
    val scheme = MaterialTheme.colorScheme
    val motion = MaterialTheme.motionScheme
    val sending = phase == ApplyPhase.Sending
    val sent = phase is ApplyPhase.Sent
    val shake = remember { Animatable(0f) }
    var shaking by remember { mutableStateOf(false) }
    val wasSending = remember { arrayOf(false) }
    LaunchedEffect(phase) {
        // A send that ended without an answer (the OTP prompt took over) just opens back up.
        val answered = wasSending[0] && (phase as? ApplyPhase.Editing)?.failure != null
        wasSending[0] = sending
        if (!answered) return@LaunchedEffect
        shaking = true
        shake.snapTo(0f)
        shake.animateTo(1f, tween(SHAKE_MILLIS, easing = LinearEasing))
        shaking = false
    }
    val check = remember { Animatable(0f) }
    val ring = remember { Animatable(0f) }
    val pop = remember { Animatable(1f) }
    LaunchedEffect(sent) {
        if (!sent) return@LaunchedEffect
        launch { pop.snapTo(0.88f); pop.animateTo(1f, motion.fastSpatialSpec()) }
        launch { check.animateTo(1f, tween(Motion.SLOW)) }
        ring.animateTo(1f, tween(Motion.DRAW, easing = EaseOutQuint))
    }
    val compact = sending || sent || shaking
    val height = ButtonSize.Md.min
    BoxWithConstraints(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        val full = maxWidth
        val width by animateDpAsState(if (compact) height else full, motion.defaultSpatialSpec())
        val fill by animateColorAsState(
            when {
                sent -> tones.success.base
                shaking -> tones.danger.base
                else -> scheme.primary
            },
            motion.defaultEffectsSpec(),
        )
        if (!compact && width >= full - 1.dp) {
            Button(onReview, Modifier.fillMaxWidth().testTag("outing.review")) { Text("Review request") }
        } else {
            val ringColor = tones.success.base
            Box(
                Modifier
                    // A decaying wobble: three swings, each smaller.
                    .offset { IntOffset((sin(shake.value * 6 * PI).toFloat() * (1 - shake.value) * 9.dp.toPx()).toInt(), 0) }
                    .graphicsLayer { scaleX = pop.value; scaleY = pop.value }
                    .size(width, height)
                    .drawWithContent {
                        if (ring.value in 0.001f..0.999f) {
                            drawCircle(ringColor.copy(alpha = 0.6f * (1 - ring.value)), size.minDimension / 2 * (1 + 0.9f * ring.value), style = Stroke(2.dp.toPx()))
                        }
                        drawContent()
                    }
                    .background(fill, CircleShape)
                    .then(if (sent) Modifier.semantics { contentDescription = "Sent" } else Modifier),
                Alignment.Center,
            ) {
                if (sending) LoadingIndicator(Modifier.size(30.dp).testTag("outing.sending"), color = scheme.onPrimary)
                if (sent) {
                    val ink = AppTheme.colors.card
                    Canvas(Modifier.size(22.dp).testTag("outing.sent")) {
                        val s = size.width / 24f
                        val path = Path().apply {
                            moveTo(5f * s, 12.5f * s)
                            lineTo(9.5f * s, 17f * s)
                            lineTo(19f * s, 7.5f * s)
                        }
                        val measure = PathMeasure().apply { setPath(path, false) }
                        val drawn = Path()
                        measure.getSegment(0f, measure.length * check.value, drawn, true)
                        drawPath(drawn, ink, style = Stroke(2.6.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
                    }
                }
            }
        }
    }
}

private const val SHAKE_MILLIS = 420
