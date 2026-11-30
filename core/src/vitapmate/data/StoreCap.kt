package vitapmate.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.observability.Log

/** Keeps the app's history small; Rust's `enforce_store_cap` holds the policy. Runs at start and after each sync. */
object StoreCap {
    suspend fun enforce(flow: String) = withContext(Dispatchers.IO) {
        attempt { AppCore.await().enforceStoreCap(flow) }
            .onFailure { e -> Log.warn("store", "trim failed: ${e::class.simpleName}", flow) }
    }
}
