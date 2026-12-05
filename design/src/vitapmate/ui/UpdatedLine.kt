package vitapmate.ui

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

val LocalUpdated = staticCompositionLocalOf<Pair<Long, Boolean>?> { null }

@Composable
fun UpdatedFooter(modifier: Modifier = Modifier) {
    val (updatedAt, _) = LocalUpdated.current ?: return
    Box(modifier.fillMaxWidth().padding(vertical = Space.md), Alignment.Center) { UpdatedLine(updatedAt, refreshing = false) }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun UpdatedLine(updatedAt: Long, refreshing: Boolean, modifier: Modifier = Modifier, busy: String = "Updating…") {
    val now by rememberNow()
    Row(modifier.testTag("page.updated"), verticalAlignment = Alignment.CenterVertically) {
        if (refreshing) {
            LoadingIndicator(Modifier.size(18.dp))
            Spacer(Modifier.width(Space.xs))
        }
        Text(
            when {
                refreshing -> busy
                updatedAt > 0 -> "Updated ${relativeTime(updatedAt * 1000, now)}"
                else -> ""
            },
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
