package vitapmate.features.coursepage

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import vitapmate.domain.CourseSection
import vitapmate.ui.AppSheet
import vitapmate.ui.Space

/** Every section of the course in a modal sheet; picking one shows its plan. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
internal fun SectionSheet(sections: List<CourseSection>, selected: String?, onPick: (String) -> Unit, onDismiss: () -> Unit) {
    AppSheet(onDismiss, "coursepage.sheet", containerColor = MaterialTheme.colorScheme.surface) {
        // Full height, so the sheet never resizes as it reaches the top (that left it "settling" and eating taps; see SemesterSheet).
        LazyColumn(
            Modifier.fillMaxWidth().fillMaxHeight(),
            contentPadding = PaddingValues(start = Space.lg, end = Space.lg, bottom = Space.lg),
            verticalArrangement = Arrangement.spacedBy(Space.sm),
        ) {
            item("title") { Text("Sections", style = MaterialTheme.typography.headlineSmallEmphasized) }
            items(sections, key = { it.classId }) { section ->
                SectionRow(section, section.classId == selected, { onPick(section.classId) })
            }
        }
    }
}
