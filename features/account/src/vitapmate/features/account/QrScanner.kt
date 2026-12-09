package vitapmate.features.account

import androidx.compose.runtime.Composable

/**
 * Launches the platform's QR code scanner. Cancelling does nothing; unavailable devices call
 * [onUnavailable].
 */
@Composable
internal fun rememberQrScanner(
    onResult: (String) -> Unit,
    onUnavailable: (String) -> Unit,
): () -> Unit = rememberQrScannerPlatform(onResult, onUnavailable)

@Composable
internal expect fun rememberQrScannerPlatform(
    onResult: (String) -> Unit,
    onUnavailable: (String) -> Unit,
): () -> Unit
