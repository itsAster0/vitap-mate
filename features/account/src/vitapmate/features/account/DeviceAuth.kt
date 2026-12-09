package vitapmate.features.account

import androidx.compose.runtime.Composable

fun interface DeviceAuth {
    fun confirm(title: String, onPassed: () -> Unit)
}

/**
 * The platform's [DeviceAuth]: verifies the user with biometrics or device credentials before
 * revealing secrets or confirming sensitive account actions.
 */
@Composable
fun rememberDeviceAuth(): DeviceAuth = rememberDeviceAuthPlatform()

@Composable
internal expect fun rememberDeviceAuthPlatform(): DeviceAuth
