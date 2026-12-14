package vitapmate.features.outing

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.FileX
import com.composables.icons.lucide.Lucide
import vitapmate.platform.IoDispatcher
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.core.OutingKind
import vitapmate.data.Docs
import vitapmate.data.askedOtp
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.platform.Platform
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.EmptyView
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.Space
import vitapmate.ui.showToast

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun PassScreen(item: String) {
    val kind = item.substringBefore(':').let { key -> OutingKind.entries.firstOrNull { it.key == key } } ?: OutingKind.GENERAL
    val passId = item.substringAfter(':')
    val loadPassDoc = rememberPassDocLoader()
    var pages by remember { mutableStateOf<List<ImageBitmap>?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    // The pass, saved, where its pages can't be drawn in the app (the browser): opened in the browser instead.
    var undrawable by remember { mutableStateOf<Doc?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    BoxWithConstraints(Modifier.fillMaxSize().testTag("outing.pass.screen"), Alignment.Center) {
        val widthPx = with(LocalDensity.current) { (maxWidth - Space.lg * 2).roundToPx() }.coerceAtLeast(1)
        LaunchedEffect(passId, attempt, widthPx) {
            failure = null
            undrawable = null
            attempt {
                pages = flow("outing.pass") { id ->
                    val doc = loadPassDoc(kind, passId, id)
                    Docs.opened(doc.id)
                    try {
                        withContext(IoDispatcher) { renderPassPdf(doc, widthPx) }
                            .also { Log.info("ui.outing", "pass shown", id, mapOf("kind" to kind.key, "pages" to "${it.size}")) }
                    } catch (e: UnsupportedOperationException) {
                        Log.info("ui.outing", "pass opens outside", id, mapOf("kind" to kind.key, "why" to e.message.orEmpty()))
                        undrawable = doc
                        null
                    }
                }
            }.onFailure { e ->
                askedOtp(e)
                failure = failureOf(e, "")
            }
            StateRegistry.report("ui.outing.pass", mapOf("kind" to kind.key, "pages" to pages?.size, "failed" to (failure != null)))
        }
        val shown = pages
        val external = undrawable
        when {
            shown != null -> LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(start = Space.lg, top = Space.sm, end = Space.lg, bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg),
                verticalArrangement = Arrangement.spacedBy(Space.md),
            ) {
                itemsIndexed(shown) { i, page ->
                    Image(
                        page,
                        "Pass page ${i + 1}",
                        Modifier.fillMaxWidth().aspectRatio(page.width.toFloat() / page.height)
                            .clip(MaterialTheme.shapes.medium).background(MaterialTheme.colorScheme.surfaceContainerLowest)
                            .testTag("outing.pass.page"),
                    )
                }
            }
            external != null -> EmptyView(
                Lucide.ExternalLink,
                "Your pass is ready",
                Modifier.testTag("outing.pass.external"),
                message = "Open it in your browser to show, print or save it. It's also saved in Docs.",
                action = { Button({ openPass(external) }) { Text("Open pass") } },
            )
            failure != null -> EmptyView(
                Lucide.FileX,
                "Couldn't get the pass",
                message = failure,
                action = { Button({ attempt++ }, variant = ButtonVariant.Outline) { Text("Try again") } },
            )
            else -> Box(Modifier.fillMaxSize(), Alignment.Center) { LoadingIndicator(Modifier.testTag("outing.pass.loading")) }
        }
    }
}

private fun openPass(doc: Doc) {
    val where = Docs.pathOf(doc) ?: doc.uri
    if (where == null || !Platform.actions.openFile(where, Docs.mimeOf(doc.file))) showToast("Couldn't open the pass", "Find it in Docs.")
}
