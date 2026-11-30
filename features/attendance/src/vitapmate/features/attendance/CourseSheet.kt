package vitapmate.features.attendance

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.AppSheet

/**
 * A course's [CourseDetail] in a modal sheet nine tenths of the window tall, under its [title]
 * and a slim drag handle; dragging it down, a tap outside or back (predictive) calls [onDismiss].
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
internal fun CourseSheet(key: String, title: String, onDismiss: () -> Unit) {
    AppSheet(onDismiss, "attendance.sheet", containerColor = MaterialTheme.colorScheme.surface, slimHandle = true) {
        // The sheet keeps clear of the gesture bar itself; no nav bar to clear in here.
        CompositionLocalProvider(LocalContentPadding provides PaddingValues()) {
            Column(Modifier.fillMaxWidth().fillMaxHeight(0.9f)) {
                CourseDetail(key, title)
            }
        }
    }
}
