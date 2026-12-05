package vitapmate.features.docs

import com.composables.icons.lucide.Files
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Utensils
import vitapmate.ui.Feature

val docsFeature = Feature("docs", "Docs", Lucide.Files, detail = { DocViewer(it) }) { DocsScreen() }

val messFeature = Feature("mess", "Mess", Lucide.Utensils, actions = { MessActions() }) { MessMenu() }
