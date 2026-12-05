package vitapmate.features.coursepage

import com.composables.icons.lucide.BookOpenText
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Feature

val coursePageFeature = Feature("coursepage", "Course page", Lucide.BookOpenText, detail = { CourseScreen(it) }) { CoursePageScreen() }
