package vitapmate.features.biometric

import com.composables.icons.lucide.FingerprintPattern
import com.composables.icons.lucide.Lucide
import vitapmate.ui.Feature

val biometricFeature = Feature("biometric", "Biometric", Lucide.FingerprintPattern) { BiometricScreen() }
