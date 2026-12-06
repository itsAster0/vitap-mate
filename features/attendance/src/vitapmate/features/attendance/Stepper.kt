package vitapmate.features.attendance

import androidx.compose.animation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Minus
import com.composables.icons.lucide.Plus
import vitapmate.ui.AppTheme
import vitapmate.ui.connected
import vitapmate.ui.nums

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun Stepper(label: String, value: Int, onChanged: (Int) -> Unit, tag: String, modifier: Modifier = Modifier, min: Int = 0, max: Int = Int.MAX_VALUE) {
    val slide = MaterialTheme.motionScheme.fastSpatialSpec<IntOffset>()
    val fade = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
    Row(modifier.fillMaxWidth().testTag(tag), verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
        FilledTonalIconButton({ onChanged(value - 1) }, modifier = Modifier.size(52.dp, 44.dp).testTag("$tag.minus"), enabled = value > min, shapes = split(0)) {
            Icon(Lucide.Minus, "Fewer to $label")
        }
        AnimatedContent(
            value,
            Modifier.width(52.dp),
            transitionSpec = {
                val up = targetState > initialState
                (slideInVertically(slide) { if (up) it else -it } + fadeIn(fade)) togetherWith
                    (slideOutVertically(slide) { if (up) -it else it } + fadeOut(fade)) using SizeTransform(clip = false)
            },
            contentAlignment = Alignment.Center,
            label = "stepper",
        ) {
            Text("$it", style = MaterialTheme.typography.titleLargeEmphasized.nums(), textAlign = TextAlign.Center)
        }
        FilledTonalIconButton({ onChanged(value + 1) }, modifier = Modifier.size(52.dp, 44.dp).testTag("$tag.plus"), enabled = value < max, shapes = split(1)) {
            Icon(Lucide.Plus, "More to $label")
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun split(i: Int): IconButtonShapes {
    val shapes = AppTheme.shapes
    return IconButtonShapes(
        connected(i, 2, shapes.cornerRadius(22.dp), shapes.cornerRadius(10.dp)),
        connected(i, 2, shapes.cornerRadius(14.dp), shapes.cornerRadius(6.dp)),
    )
}
