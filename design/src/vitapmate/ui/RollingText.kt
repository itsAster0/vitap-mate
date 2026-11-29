package vitapmate.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.IntOffset

/**
 * [text] whose changed characters roll like an odometer: up when the number grows, down when it
 * shrinks, the rest holding still. Characters line up from the right, so 9 → 10 rolls only the
 * units and adds a tens digit. The first frame shows it as is; read out as one piece of text.
 */
@Composable
fun RollingText(text: String, modifier: Modifier = Modifier, style: TextStyle = LocalTextStyle.current, color: Color = Color.Unspecified) {
    val previous = remember { mutableStateOf(text) }
    val up = numberIn(text) >= numberIn(previous.value)
    SideEffect { previous.value = text }
    val spatial = MaterialTheme.motionScheme.defaultSpatialSpec<IntOffset>()
    val effects = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
    Row(modifier.clearAndSetSemantics { this.text = AnnotatedString(text) }) {
        text.forEachIndexed { i, ch ->
            key(text.length - i) {
                AnimatedContent(
                    ch,
                    transitionSpec = {
                        val sign = if (up) 1 else -1
                        (slideInVertically(spatial) { it * sign } + fadeIn(effects))
                            .togetherWith(slideOutVertically(spatial) { -it * sign } + fadeOut(effects))
                            .using(SizeTransform(clip = true))
                    },
                    label = "digit",
                ) { c -> Text(c.toString(), style = style, color = color, maxLines = 1, softWrap = false) }
            }
        }
    }
}

private fun numberIn(text: String): Double = text.filter { it.isDigit() || it == '.' }.toDoubleOrNull() ?: 0.0
