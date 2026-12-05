package vitapmate.features.wrapped

import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Sparkles
import vitapmate.ui.Feature

const val WRAPPED = "wrapped"

val wrappedFeature = Feature(WRAPPED, "Wrapped", Lucide.Sparkles, fullScreen = true) { WrappedScreen() }
