package vitapmate.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Sparkles
import androidx.compose.material3.Surface

/** Opens Settings at the insights toggle; the app provides it. */
val LocalOpenInsights = staticCompositionLocalOf<(() -> Unit)?> { null }

/**
 * A small centred pill where a screen's insights would be, while they're off: VTOP's numbers
 * only. Taps open Settings at the toggle ([LocalOpenInsights]).
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun InsightsHint(modifier: Modifier = Modifier) {
    val open = LocalOpenInsights.current
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Surface(
            onClick = { open?.invoke() },
            enabled = open != null,
            shape = CircleShape,
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.testTag("insights.hint"),
        ) {
            Row(Modifier.padding(start = Space.md, top = Space.sm, end = Space.sm, bottom = Space.sm), verticalAlignment = Alignment.CenterVertically) {
                Icon(Lucide.Sparkles, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.width(Space.sm))
                Text("Turn on Insights in Settings for tips & calculators", style = MaterialTheme.typography.labelLarge)
                if (open != null) Icon(Lucide.ChevronRight, null, Modifier.padding(start = Space.xs).size(16.dp))
            }
        }
    }
}
