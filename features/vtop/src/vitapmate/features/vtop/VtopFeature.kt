package vitapmate.features.vtop

import com.composables.icons.lucide.Globe
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Feature

val vtopFeature = Feature("vtop", "VTOP", Lucide.Globe, fullScreen = true) { VtopScreen() }
