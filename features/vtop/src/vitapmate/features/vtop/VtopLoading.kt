package vitapmate.features.vtop

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import vitapmate.ui.Space

/** While the session is prepared (the Flutter app's `VtopWebviewLoading`); says so after 15 s. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun VtopLoading(reconnecting: Boolean) {
    var slow by remember(reconnecting) { mutableStateOf(false) }
    LaunchedEffect(reconnecting) {
        delay(15_000)
        slow = true
    }
    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).testTag("vtop.loading"), Alignment.Center) {
        Column(
            Modifier.widthIn(max = 340.dp).padding(Space.xl),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(Space.sm),
        ) {
            ContainedLoadingIndicator(Modifier.size(72.dp))
            Text(
                if (reconnecting) "Reconnecting to VTOP" else "Opening VTOP",
                style = MaterialTheme.typography.titleMediumEmphasized,
                modifier = Modifier.padding(top = Space.md),
            )
            Text(
                if (slow) "VTOP is taking longer than usual. Please keep waiting." else "Preparing your login session securely.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
    }
}
