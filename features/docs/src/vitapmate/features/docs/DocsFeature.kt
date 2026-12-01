package vitapmate.features.docs

import com.composables.icons.lucide.Files
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Utensils
import vitapmate.ui.Feature

/** Docs: saved files (VTOP downloads, outing passes, imports) and the mess menu; the viewer is its detail. */
val docsFeature = Feature("docs", "Docs", Lucide.Files, detail = { DocViewer(it) }) { DocsScreen() }

/** The mess menu in use ([MessMenu]), with its bar's actions. */
val messFeature = Feature("mess", "Mess", Lucide.Utensils, actions = { MessActions() }) { MessMenu() }
