package vitapmate.features.docs

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.withContext
import vitapmate.core.Doc
import vitapmate.data.Docs
import vitapmate.data.attempt
import vitapmate.data.orNull
import vitapmate.ui.AppTheme
import vitapmate.ui.Space
import vitapmate.ui.ZoomRecenter
import vitapmate.ui.rememberZoom
import vitapmate.ui.zoomGestures
import vitapmate.ui.zoomed

/** Platform-neutral open PDF document (implemented by `PdfViewAndroid.kt` and `PdfViewIos.kt`). */
internal interface PdfDocument {
    val ratios: List<Float>
    suspend fun renderPage(index: Int, widthPx: Int): ImageBitmap
    fun close()
}

@OptIn(FlowPreview::class)
@Composable
internal fun PdfDocumentView(doc: Doc, embedded: Boolean, onFailed: (Throwable) -> Unit) {
    val pdf by produceState<PdfDocument?>(null, doc.uri) {
        value = attempt { withContext(Dispatchers.IO) { openPdfDocument(doc) } }.onFailure(onFailed).getOrNull()
    }
    val open = pdf ?: return Box(Modifier.fillMaxSize())
    DisposableEffect(open) { onDispose { open.close() } }
    val list = rememberLazyListState(doc.page.coerceIn(0, (open.ratios.size - 1).coerceAtLeast(0)))
    val zoom = rememberZoom(if (embedded) 1f else doc.zoom.toFloat())
    if (!embedded) {
        LaunchedEffect(list, zoom) {
            snapshotFlow { list.firstVisibleItemIndex to zoom.scale }.debounce(500).collect { (page, scale) -> Docs.saveView(doc.id, page, scale) }
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize().clipToBounds().zoomGestures(zoom, list = true).testTag("docs.viewer.pdf")) {
        // Pages render at 1.5× the screen width, sharp enough up to about 2× zoom.
        val px = with(LocalDensity.current) { (maxWidth.toPx() * 1.5f).toInt().coerceAtMost(2400) }
        LazyColumn(
            Modifier.fillMaxSize().zoomed(zoom),
            list,
            PaddingValues(Space.sm),
            verticalArrangement = Arrangement.spacedBy(Space.sm),
        ) {
            itemsIndexed(open.ratios) { i, ratio ->
                val page by produceState<ImageBitmap?>(null, i, px) { value = orNull { open.renderPage(i, px) } }
                Box(
                    Modifier.fillMaxWidth().aspectRatio(ratio).clip(AppTheme.shapes.tight).background(AppTheme.colors.card).testTag("docs.viewer.page.$i"),
                ) {
                    page?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds) }
                }
            }
        }
        if (!embedded) ZoomRecenter(zoom, "docs.viewer.recenter")
    }
}
