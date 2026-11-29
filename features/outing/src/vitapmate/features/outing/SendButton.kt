package vitapmate.features.outing

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.EaseOutQuint
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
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
