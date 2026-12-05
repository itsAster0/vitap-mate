package vitapmate.features.outing

import com.composables.icons.lucide.DoorOpen
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Feature

val outingFeature = Feature("outing", "Outing", Lucide.DoorOpen, detail = { item -> PassScreen(item) }) { OutingScreen() }
