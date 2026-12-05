package vitapmate.features.outing

import androidx.compose.animation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import vitapmate.ui.AppTheme
import vitapmate.ui.Motion
import vitapmate.core.OutingResult
import kotlinx.coroutines.delay
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.AppSheet
import vitapmate.ui.rememberAppSheetState
import androidx.compose.ui.platform.testTag
import vitapmate.ui.Space

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
internal fun ApplySheet(
    title: String,
    subtitle: String?,
    phase: ApplyPhase,
    tag: String,
    onReview: () -> Unit,
    onDismiss: () -> Unit,
    onSent: (OutingResult) -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val sending = phase == ApplyPhase.Sending || phase is ApplyPhase.Sent
    if (phase is ApplyPhase.Sent) LaunchedEffect(phase) {
        delay(Motion.LINGER.toLong())
        onSent(phase.result)
    }
    val failure = (phase as? ApplyPhase.Editing)?.failure
    val busy by rememberUpdatedState(sending)
    AppSheet({ if (!busy) onDismiss() }, tag, rememberAppSheetState { it != SheetValue.Hidden || !busy }, MaterialTheme.colorScheme.surface) {
        CompositionLocalProvider(LocalContentPadding provides PaddingValues()) {
            // Full height, so the sheet never resizes as it reaches the top (that left it "settling" and eating taps; see SemesterSheet).
            Column(Modifier.fillMaxWidth().fillMaxHeight().imePadding()) {
                Column(Modifier.padding(horizontal = Space.xl)) {
                    Text(title, style = MaterialTheme.typography.headlineSmallEmphasized)
                    subtitle?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                }
                Column(
                    Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = Space.xl, vertical = Space.lg),
                    content = content,
                )
                Column(Modifier.padding(start = Space.xl, end = Space.xl, bottom = Space.lg)) {
                    AnimatedVisibility(failure != null, enter = fadeIn() + expandVertically(), exit = fadeOut() + shrinkVertically()) {
                        Text(
                            failure.orEmpty(),
                            Modifier.fillMaxWidth().padding(bottom = Space.sm)
                                .background(AppTheme.tones.danger.subtle, MaterialTheme.shapes.medium)
                                .padding(Space.md).testTag("outing.failure"),
                            style = MaterialTheme.typography.bodySmall,
                            color = AppTheme.tones.danger.onSubtle,
                        )
                    }
                    SendButton(phase, onReview)
                }
            }
        }
    }
}
