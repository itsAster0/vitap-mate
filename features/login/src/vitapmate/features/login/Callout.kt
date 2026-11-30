package vitapmate.features.login

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import vitapmate.ui.Space
import vitapmate.ui.Tone

/** A note on a tone's quiet fill with an icon; [extra] goes under the text. */
@Composable
internal fun Callout(icon: ImageVector, tone: Tone, text: String, extra: @Composable () -> Unit = {}) {
    Column(Modifier.fillMaxWidth().background(tone.subtle, MaterialTheme.shapes.medium).padding(Space.md)) {
        Row(horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
            Icon(icon, null, Modifier.size(18.dp), tint = tone.base)
            Text(text, style = MaterialTheme.typography.bodySmall, color = tone.onSubtle)
        }
        Spacer(Modifier.height(Space.xs))
        extra()
    }
}
