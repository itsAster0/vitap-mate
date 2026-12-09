package vitapmate.data

internal actual suspend fun <T> duringSignIn(block: suspend () -> T): T = block()
