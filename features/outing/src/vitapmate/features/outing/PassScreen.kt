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
import com.composables.icons.lucide.FileX
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.core.OutingKind
import vitapmate.data.Docs
import vitapmate.data.askedOtp
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.EmptyView
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.Space

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun PassScreen(item: String) {
    val kind = item.substringBefore(':').let { key -> OutingKind.entries.firstOrNull { it.key == key } } ?: OutingKind.GENERAL
    val passId = item.substringAfter(':')
    val loadPassDoc = rememberPassDocLoader()
    var pages by remember { mutableStateOf<List<ImageBitmap>?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    BoxWithConstraints(Modifier.fillMaxSize().testTag("outing.pass.screen"), Alignment.Center) {
        val widthPx = with(LocalDensity.current) { (maxWidth - Space.lg * 2).roundToPx() }.coerceAtLeast(1)
        LaunchedEffect(passId, attempt, widthPx) {
            failure = null
            attempt {
                pages = flow("outing.pass") { id ->
                    val doc = loadPassDoc(kind, passId, id)
                    Docs.opened(doc.id)
                    withContext(Dispatchers.IO) { renderPassPdf(doc, widthPx) }
                        .also { Log.info("ui.outing", "pass shown", id, mapOf("kind" to kind.key, "pages" to "${it.size}")) }
                }
            }.onFailure { e ->
                askedOtp(e)
                failure = failureOf(e, "")
            }
            StateRegistry.report("ui.outing.pass", mapOf("kind" to kind.key, "pages" to pages?.size, "failed" to (failure != null)))
        }
        val shown = pages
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
