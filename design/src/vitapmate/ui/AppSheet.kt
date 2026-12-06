package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.SheetValue
import androidx.compose.material3.rememberBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun rememberAppSheetState(halfStop: Boolean = false, confirmValueChange: (SheetValue) -> Boolean = { true }): SheetState =
    rememberBottomSheetState(
        SheetValue.Hidden,
        enabledValues = if (halfStop) SheetValue.entries.toSet() else setOf(SheetValue.Hidden, SheetValue.Expanded),
        confirmValueChange = confirmValueChange,
    )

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
    val shapes = AppTheme.shapes
    val sheetShape = if (AppTheme.design.config.cornerScale <= 0.05f) RectangleShape
    else RoundedCornerShape(topStart = shapes.cornerRadius(28.dp), topEnd = shapes.cornerRadius(28.dp))
    ModalBottomSheet(
        onDismiss,
        Modifier.semantics { testTagsAsResourceId = true }.testTag(tag),
        state,
        shape = sheetShape,
        containerColor = containerColor,
        dragHandle = if (slimHandle) {
            {
                Box(Modifier.fillMaxWidth().padding(top = Space.sm, bottom = Space.xs), Alignment.Center) {
                    Box(Modifier.size(32.dp, 4.dp).background(MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.4f), shapes.pill))
                }
            }
        } else {
            { BottomSheetDefaults.DragHandle(shape = shapes.pill) }
        },
        content = content,
    )
}
