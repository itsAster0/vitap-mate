package vitapmate.features.developer

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import vitapmate.data.attempt
import vitapmate.observability.Inspector
import vitapmate.observability.Log

internal actual suspend fun exportLogsPath(): String? = attempt {
    withContext(Dispatchers.IO) { Inspector.exportFile().path }
}.getOrElse {
    Log.error("ui.inspector", "export failed: $it")
    null
}
