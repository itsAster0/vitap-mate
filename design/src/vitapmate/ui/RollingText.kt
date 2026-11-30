package vitapmate.ui

import androidx.compose.animation.*
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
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
