package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp

/**
 * A sheet that opens straight at its height, unless [halfStop] gives it M3's half-height stop.
 * [confirmValueChange] can hold it open (while sending).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun rememberAppSheetState(halfStop: Boolean = false, confirmValueChange: (SheetValue) -> Boolean = { true }): SheetState =
    rememberBottomSheetState(
        SheetValue.Hidden,
        enabledValues = if (halfStop) SheetValue.entries.toSet() else setOf(SheetValue.Hidden, SheetValue.Expanded),
        confirmValueChange = confirmValueChange,
    )

/**
 * The app's bottom sheet, tagged [tag] (as a resource id: a sheet is its own window), with a tap
 * of [OpenHaptic] unless [haptic] is off (a sheet the user didn't open). [slimHandle] is a slimmer
 * drag handle than M3's (22 dp above and below), so the title sits higher.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalComposeUiApi::class)
@Composable
fun AppSheet(
    onDismiss: () -> Unit,
    tag: String,
    state: SheetState = rememberAppSheetState(),
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
    haptic: Boolean = true,
    slimHandle: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    if (haptic) OpenHaptic()
    ModalBottomSheet(
        onDismiss,
        Modifier.semantics { testTagsAsResourceId = true }.testTag(tag),
        state,
        containerColor = containerColor,
        dragHandle = if (slimHandle) {
            {
                Box(Modifier.fillMaxWidth().padding(top = Space.sm, bottom = Space.xs), Alignment.Center) {
                    Box(Modifier.size(32.dp, 4.dp).background(MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.4f), CircleShape))
                }
            }
        } else {
            { BottomSheetDefaults.DragHandle() }
        },
        content = content,
    )
}
