package vitapmate.features.outing

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.DoorOpen
import com.composables.icons.lucide.Lucide
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.CoreError
import vitapmate.core.GeneralOuting
import vitapmate.core.OutingAction
import vitapmate.core.OutingFact
import vitapmate.core.OutingKind
import vitapmate.core.OutingRequest
import vitapmate.core.OutingResult
import vitapmate.core.OutingStanding
import vitapmate.core.PageId
import vitapmate.core.WeekendOuting
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.PageHandle
import vitapmate.data.PageState
import vitapmate.data.askedOtp
import vitapmate.data.problemOf
import vitapmate.data.rememberPage
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.ui.EmptyView
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.LocalOpenDetail
import vitapmate.ui.PageScaffold
import vitapmate.ui.ScrollToTopOnReselect
import vitapmate.ui.SectionHeader
import vitapmate.ui.Space
import vitapmate.ui.UpdatedFooter
import vitapmate.ui.showToast
import vitapmate.data.attempt
import com.composables.icons.lucide.CirclePause
import vitapmate.core.ClientConfigView
import vitapmate.core.PausedScope
import vitapmate.core.StatusFixAction
import vitapmate.data.AppStore
import vitapmate.platform.Platform
import vitapmate.ui.AppTheme
import vitapmate.ui.BottomDockState
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ButtonVariant
import vitapmate.ui.Callout
import vitapmate.ui.LocalOpenNotice
import vitapmate.ui.LocalOpenUpdateUrl
import vitapmate.ui.noticeById
import vitapmate.ui.pausedFor

private class Summary(val open: Boolean, val notice: String, val facts: List<OutingFact>, val requests: List<OutingRequest>)

@Composable
internal fun OutingList(kind: OutingKind) {
    var applying by rememberSaveable(kind) { mutableStateOf(false) }
    when (kind) {
        OutingKind.GENERAL, OutingKind.VACATION -> {
            val id = if (kind == OutingKind.VACATION) PageId.VacationOuting else PageId.GeneralOuting
            val page = rememberPage<GeneralOuting>(id, item = kind.key)
            Requests(kind, page, { Summary(it.open, it.notice, it.facts, it.requests) }) { applying = true }
            val form = (page.state as? PageState.Ready)?.data
            if (applying && form != null) GeneralSheet(kind, form, onDismiss = { applying = false }, onMaybeSent = { AppScope.launch { refreshAfterWrite(page, "apply") } }) { result -> sent(page, result); applying = false }
        }
        OutingKind.WEEKEND -> {
            val page = rememberPage<WeekendOuting>(PageId.WeekendOuting, item = kind.key)
            Requests(kind, page, { Summary(it.open, it.notice, it.facts, it.requests) }) { applying = true }
            val form = (page.state as? PageState.Ready)?.data
            if (applying && form != null) WeekendSheet(form, onDismiss = { applying = false }, onMaybeSent = { AppScope.launch { refreshAfterWrite(page, "apply") } }) { result -> sent(page, result); applying = false }
        }
    }
}

private fun sent(page: PageHandle<*>, result: OutingResult) {
    showToast("Request sent", result.message)
    AppScope.launch { refreshAfterWrite(page, "apply") }
}

internal suspend fun refreshAfterWrite(page: PageHandle<*>, trigger: String) {
    try {
        page.refresh(trigger)
    } catch (_: CancellationException) {
        // The screen is gone; its next open fetches.
    }
}

internal fun failureOf(e: Throwable, flow: String): String =
    (e as? CoreError.Other)?.reason?.takeIf { it.isNotBlank() } ?: problemOf(e, flow).message

@Composable
private fun <T> Requests(kind: OutingKind, page: PageHandle<T>, summary: (T) -> Summary, onApply: () -> Unit) {
    val scope = rememberCoroutineScope()
    val loadPassDoc = rememberPassDocLoader()
    val openDetail = LocalOpenDetail.current
    var cancelling by remember { mutableStateOf(setOf<String>()) }
    var passLoading by remember { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf<OutingRequest?>(null) }
    val list = rememberLazyListState()
    ScrollToTopOnReselect(list)
    val config = AppStore.view.clientConfig
    val writesPaused = remember(config) { config.pausedFor("vtop_writes") }
    PageScaffold(
        page.state,
        { page.refresh("pull") },
        isEmpty = { false },
        empty = {},
    ) { data ->
        val s = summary(data)
        LaunchedEffect(s.requests, s.open, cancelling, passLoading) {
            StateRegistry.report(
                "ui.outing",
                mapOf(
                    "tab" to kind.key,
                    "open" to s.open,
                    "requests" to s.requests.size,
                    "pending" to s.requests.count { it.standing == OutingStanding.PENDING },
                    "cancellable" to s.requests.count { it.cancelId != null },
                    "passes" to s.requests.count { it.passId != null },
                    "cancelling" to cancelling.size,
                    "passLoading" to (passLoading != null),
                ),
            )
        }
        LazyColumn(
            Modifier.fillMaxSize().testTag("outing.list.${kind.key}"),
            list,
            contentPadding = PaddingValues(
                start = Space.sm,
                top = Space.xs,
                end = Space.sm,
                bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg,
            ),
            verticalArrangement = Arrangement.spacedBy(Space.sm),
        ) {
            writesPaused?.let { p -> item(key = "paused") { WritesPausedCallout(p, config, Modifier.animateItem()) } }
            item(key = "rules") { RulesPanel(s.open, s.notice, s.facts, onApply, Modifier.animateItem(), paused = writesPaused != null) }
            item(key = "header") {
                SectionHeader("Your requests", Modifier.animateItem()) { Text("${s.requests.size}") }
            }
            if (s.requests.isEmpty()) item(key = "empty") { EmptyView(Lucide.DoorOpen, "No requests yet", Modifier.fillMaxWidth().animateItem().testTag("outing.empty")) }
            items(s.requests, key = { it.key }) { r ->
                RequestCard(
                    r,
                    onPass = r.passId?.let { passId ->
                        {
                            if (passLoading == null) scope.launch {
                                passLoading = r.key
                                try {
                                    attempt {
                                        flow("outing.pass") { id ->
                                            Log.info("ui.outing", "pass", id, mapOf("kind" to kind.key))
                                            loadPassDoc(kind, passId, id)
                                        }
                                        openDetail.open("${kind.key}:$passId", "Outing pass")
                                    }.onFailure { e -> if (!askedOtp(e)) showToast("Couldn't get the pass", failureOf(e, "")) }
                                } finally {
                                    passLoading = null
                                }
                            }
                        }
                    },
                    passLoading = passLoading == r.key,
                    onCancel = r.cancelId?.let { { confirm = r } },
                    cancelling = r.key in cancelling,
                    modifier = Modifier.animateItem().testTag("outing.request.${r.key}"),
                )
            }
            item(key = "footer") { UpdatedFooter(Modifier.animateItem()) }
        }
    }
    confirm?.let { r ->
        CancelDialog(r, onDismiss = { confirm = null }) {
            confirm = null
            val cancelId = r.cancelId ?: return@CancelDialog
            cancelling = cancelling + r.key
            AppScope.launch {
                attempt {
                    val result = flow("outing.cancel") { id ->
                        Log.info("ui.outing", "cancel", id, mapOf("kind" to kind.key))
                        withContext(Dispatchers.IO) { AppCore.await().outingAction(id, OutingAction.Cancel(kind, cancelId)) }
                    }
                    showToast(if (result.done) "Request cancelled" else "Couldn't cancel", result.message)
                }.onFailure { e -> if (!askedOtp(e)) showToast("Couldn't cancel", failureOf(e, "")) }
                refreshAfterWrite(page, "cancel")
                cancelling = cancelling - r.key
            }
        }
    }
}

/** Says requests are paused before the student fills the form, with the one fix there is. */
@Composable
private fun WritesPausedCallout(paused: PausedScope, config: ClientConfigView, modifier: Modifier = Modifier) {
    val openUpdate = LocalOpenUpdateUrl.current
    val openNotice = LocalOpenNotice.current
    val update = paused.fixAction as? StatusFixAction.Update
    val note = paused.noticeId?.let(config::noticeById)?.takeIf { openNotice != null }
    // The update button here is the offer, so the floating update pill steps aside.
    if (update != null) DisposableEffect(Unit) {
        BottomDockState.registerUpdateOffer("outing.paused")
        onDispose { BottomDockState.unregisterUpdateOffer("outing.paused") }
    }
    Callout(
        Lucide.CirclePause,
        if (update != null) AppTheme.tones.accentTone else AppTheme.tones.warning,
        listOfNotNull(paused.etaDetail, paused.message.takeIf { it.isNotBlank() }).joinToString(" · "),
        modifier.testTag("outing.paused"),
        title = paused.title,
    ) {
        when {
            update != null -> Button(
                { openUpdate?.invoke(update.url) ?: Platform.actions.openUrl(update.url) },
                Modifier.padding(top = Space.sm).testTag("outing.paused.update"),
                variant = ButtonVariant.Tonal,
                size = ButtonSize.Sm,
            ) { Text("Update") }
            note != null -> Button({ openNotice?.invoke(note) }, Modifier.padding(top = Space.sm).testTag("outing.paused.note"), variant = ButtonVariant.Ghost, size = ButtonSize.Sm) { Text("Read note") }
        }
    }
}
