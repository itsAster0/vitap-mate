package vitapmate.features.account

import androidx.compose.runtime.Composable

@Composable
internal expect fun rememberNotificationPermissionRequester(onResult: (Boolean) -> Unit): () -> Unit

/** Blocks taps through an overlay another app draws over sensitive consent UI (tapjacking). */
@Composable
internal expect fun GuardTapjacking()

@Composable
internal expect fun FeedbackBackHandler(onBack: () -> Unit)
