package vitapmate.ui

import androidx.compose.animation.*
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.unit.IntOffset

private class RollingLatch(val initial: String) {
    var changed = false
}

@Composable
fun RollingText(text: String, modifier: Modifier = Modifier, style: TextStyle = LocalTextStyle.current, color: Color = Color.Unspecified) {
    val latch = remember { RollingLatch(text) }
    if (text != latch.initial) latch.changed = true
    if (!latch.changed) {
        Text(text, modifier, style = style, color = color, maxLines = 1, softWrap = false)
        return
    }
    val previous = remember { mutableStateOf(latch.initial) }
    val prev = previous.value
    val up = numberIn(text) >= numberIn(prev)
    SideEffect { previous.value = text }
    val spatial = MaterialTheme.motionScheme.defaultSpatialSpec<IntOffset>()
    val effects = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
    Row(modifier.clearAndSetSemantics { this.text = AnnotatedString(text) }) {
        text.forEachIndexed { i, ch ->
            val fromRight = text.length - i
            key(fromRight) {
                val startCh = prev.getOrNull(prev.length - fromRight) ?: ch
                val state = remember { MutableTransitionState(startCh) }
                state.targetState = ch
                val transition = rememberTransition(state, label = "digit")
                transition.AnimatedContent(
                    transitionSpec = {
                        val sign = if (up) 1 else -1
                        (slideInVertically(spatial) { it * sign } + fadeIn(effects))
                            .togetherWith(slideOutVertically(spatial) { -it * sign } + fadeOut(effects))
                            .using(SizeTransform(clip = true))
                    },
                ) { c -> Text(c.toString(), style = style, color = color, maxLines = 1, softWrap = false) }
            }
        }
    }
}

private fun numberIn(text: String): Double = text.filter { it.isDigit() || it == '.' }.toDoubleOrNull() ?: 0.0
