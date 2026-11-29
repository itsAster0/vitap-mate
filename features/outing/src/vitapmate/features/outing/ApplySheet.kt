package vitapmate.features.outing

import vitapmate.ui.OpenHaptic
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import vitapmate.ui.AppTheme
import vitapmate.ui.Motion
import vitapmate.core.OutingResult
import kotlinx.coroutines.delay
import androidx.compose.runtime.LaunchedEffect
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.Space

/**
 * An apply sheet: title and the room, the fields scrolling, VTOP's refusal (the [phase]'s
 * failure) and the Review button ([SendButton]: progress while sending). While sending it stays
 * open: the request is on its way and its answer shows here. Once VTOP confirms, the check holds a
 * moment, then [onSent] gets the result.
 */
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
    val sheet = rememberBottomSheetState(
        initialValue = SheetValue.Hidden,
        enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded),
        confirmValueChange = { it != SheetValue.Hidden || !busy },
    )
    OpenHaptic()
    ModalBottomSheet(
        { if (!busy) onDismiss() },
        // A sheet is its own window: its tags need their own resource ids.
        Modifier.semantics { testTagsAsResourceId = true }.testTag(tag),
        sheet,
        containerColor = MaterialTheme.colorScheme.surface,
    ) {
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
