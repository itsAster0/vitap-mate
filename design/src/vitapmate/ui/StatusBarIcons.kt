package vitapmate.ui

import androidx.compose.runtime.Composable

/**
 * Overrides the system status bar icon contrast while composed (`dark = true` draws dark icons for
 * a light top surface, `dark = false` draws light icons for a dark top surface), restoring the
 * previous state when leaving.
 */
@Composable
expect fun StatusBarIcons(dark: Boolean)
