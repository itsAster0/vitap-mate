package vitapmate.data

import vitapmate.platform.appContext

internal actual suspend fun <T> duringSignIn(block: suspend () -> T): T {
    SignInService.start(appContext)
    return try {
        block()
    } finally {
        SignInService.stop(appContext)
    }
}
