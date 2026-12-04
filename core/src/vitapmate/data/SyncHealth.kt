package vitapmate.data

import androidx.compose.runtime.*
import vitapmate.domain.SyncHealth

/**
 * How background sync stands, as Rust last told it ([vitapmate.core.AppEvents.onSyncHealth]):
 * Rust keeps it with the settings and changes it (`Core.setSyncHealth`, a background sync's OTP,
 * `syncHealthResumeIf`, and after each background run).
 */
object SyncHealthState {
    var health by mutableStateOf<SyncHealth>(SyncHealth.Active(0u))
        private set

    /** Why it is paused, as shown ("Paused: …"); null while active. */
    var pausedText by mutableStateOf<String?>(null)
        private set

    internal fun mirror(now: SyncHealth, paused: String?) {
        health = now
        pausedText = paused
    }
}

/** Whether Rust's foreground Fetch all (`RunKey.FetchAll`) is currently running. */
object FetchAllState {
    var running by mutableStateOf(false)
        private set

    internal fun mirror(now: Boolean) {
        running = now
    }
}
