@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.features.account

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.ObjCObjectVar
import kotlinx.cinterop.alloc
import kotlinx.cinterop.memScoped
import kotlinx.cinterop.ptr
import kotlinx.cinterop.value
import platform.Foundation.NSError
import platform.LocalAuthentication.LAContext
import platform.LocalAuthentication.LAErrorPasscodeNotSet
import platform.LocalAuthentication.LAPolicyDeviceOwnerAuthentication
import vitapmate.observability.Log
import vitapmate.platform.postMain
import vitapmate.ui.showToast

/**
 * iOS [DeviceAuth]: uses Face ID, Touch ID, or the device passcode via [LAContext]. A device
 * without a passcode passes straight through, matching Android's behavior.
 */
@Composable
internal actual fun rememberDeviceAuthPlatform(): DeviceAuth = remember {
    DeviceAuth { title, onPassed ->
        val context = LAContext()
        val canEvaluate = memScoped {
            val error = alloc<ObjCObjectVar<NSError?>>()
            val ok = context.canEvaluatePolicy(LAPolicyDeviceOwnerAuthentication, error.ptr)
            if (!ok) {
                val err = error.value
                if (err?.code == LAErrorPasscodeNotSet) {
                    onPassed()
                } else {
                    Log.warn("ui.device_auth", "canEvaluatePolicy failed", fields = mapOf("code" to "${err?.code}"))
                    showToast("Couldn't check it's you", "Please try again.")
                }
            }
            ok
        }
        if (!canEvaluate) return@DeviceAuth
        context.evaluatePolicy(LAPolicyDeviceOwnerAuthentication, localizedReason = title) { success, err ->
            postMain {
                if (success) {
                    Log.info("ui.device_auth", "passed")
                    onPassed()
                } else {
                    Log.info("ui.device_auth", "not passed", fields = mapOf("code" to "${err?.code}"))
                }
            }
        }
    }
}
