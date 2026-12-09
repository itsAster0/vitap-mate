package vitapmate.features.outing

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.core.FileLink
import vitapmate.core.OutingKind
import vitapmate.data.AppCore
import vitapmate.observability.Log

internal interface PassPlatform {
    suspend fun downloadPass(
        id: String,
        source: String,
        flow: String,
        reuse: Boolean,
        link: suspend () -> FileLink,
    ): Pair<Doc, Boolean>
}

@Composable
internal expect fun rememberPassPlatform(): PassPlatform

/** Each page of [doc] [widthPx] pixels wide, on white (a PDF page has no background). Blocking: off the main thread. */
internal expect fun renderPassPdf(doc: Doc, widthPx: Int): List<ImageBitmap>

@Composable
internal fun rememberPassDocLoader(): suspend (OutingKind, String, String) -> Doc {
    val platform = rememberPassPlatform()
    return remember(platform) { { kind, passId, flow -> passDoc(platform, kind, passId, flow) } }
}

internal suspend fun passDoc(platform: PassPlatform, kind: OutingKind, passId: String, flow: String): Doc {
    val (doc, kept) = platform.downloadPass("outing:$passId", "outing", flow, reuse = true) {
        withContext(Dispatchers.IO) { AppCore.await().outingPassLink(flow, kind, passId) }
    }
    Log.info("ui.outing", if (kept) "pass from docs" else "pass saved to docs", flow, mapOf("kind" to kind.key, "bytes" to "${doc.size}"))
    return doc
}
