package vitapmate.data

import androidx.compose.runtime.*
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.OtpChallenge
import vitapmate.core.PageActivity
import vitapmate.core.PageContent
import vitapmate.core.PageId
import vitapmate.core.PageListener
import vitapmate.core.PageSnapshot
import vitapmate.core.PageStatus
import vitapmate.core.PageWatch
import vitapmate.core.pageIdName
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.platform.PlatformLock
import vitapmate.platform.postMain
import vitapmate.platform.withPlatformLock

/** Whether the screen hosting a [rememberPage] watch is currently visible to the user. */
val LocalPageVisible = compositionLocalOf { true }

internal data class PageCacheKey(val page: PageId, val item: String, val semester: String?)
internal data class CachedPage(val data: Any, val updatedAt: Long)

/** Bounded process-local LRU mirror of Ready pages so revisits open directly in [PageState.Ready]. */
internal object PageMemoryCache {
    private const val MAX_ENTRIES = 12
    private val lock = PlatformLock()
    private val entries = LinkedHashMap<PageCacheKey, CachedPage>()

    fun get(key: PageCacheKey): CachedPage? = withPlatformLock(lock) {
        val hit = entries.remove(key) ?: return@withPlatformLock null
        entries[key] = hit
        hit
    }

    fun put(key: PageCacheKey, data: Any, updatedAt: Long) = withPlatformLock(lock) {
        entries.remove(key)
        entries[key] = CachedPage(data, updatedAt)
        if (entries.size > MAX_ENTRIES) {
            entries.remove(entries.keys.first())
        }
    }

    fun remove(key: PageCacheKey) = withPlatformLock(lock) {
        entries.remove(key)
    }

    fun clear() = withPlatformLock(lock) {
        entries.clear()
    }
}

/**
 * A VTOP page on a screen ([rememberPage]). Rust's watch decides when to fetch and pushes delta
 * snapshots ([PageSnapshot]): always the latest [PageStatus], with decoded [PageContent] only on
 * initial cached delivery or when `(semester, updatedAt)` changes. Rust logs every change as
 * `ui.<id>`; this reports it to [StateRegistry] as `page.<id>`. State changes on the main thread.
 */
@Stable
class PageHandle<T> internal constructor(
    val id: String,
    private val scope: CoroutineScope,
    private val cacheKey: PageCacheKey? = null,
    initialData: T? = null,
    initialUpdatedAt: Long? = null,
    private val extract: (PageContent) -> T?,
) : PageListener {
    var state: PageState<T> by mutableStateOf(
        if (initialData != null && initialUpdatedAt != null) PageState.Ready(initialData, initialUpdatedAt, PageActivity.Idle)
        else PageState.Loading(),
    )
        private set

    private val watch = CompletableDeferred<PageWatch>()

    // Main thread only.
    private var status: PageStatus = PageStatus.Loading(null)
    private var data: T? = initialData
    private var dataAt: Long? = initialUpdatedAt
    private var closed = false
    private var visible = true
    private var current: PageWatch? = null
    private var lastProblem: Problem? = null

    override fun onSnapshot(snapshot: PageSnapshot) {
        postMain { show(snapshot) }
    }

    /**
     * Fetches fresh data in a flow `<id>.refresh`; [trigger] says why (`pull`, `button`, `retry`,
     * `otp`, ...); [user] false for automatic ones (their failure is [Problem.userInitiated]
     * false: no toast by default). Never throws (but cancellation): a failure goes into
     * [PageActivity.Stale], or [PageState.Failed] with nothing cached. A refresh while one runs
     * joins it.
     */
    suspend fun refresh(trigger: String, user: Boolean = true) {
        // A failure is in the state and the log already.
        attempt {
            flow("$id.refresh") { f ->
                val w = watch.await()
                withContext(Dispatchers.IO) { w.refresh(f, trigger, user) }
            }
        }
    }

    suspend fun reloadCache() {
        attempt {
            flow("$id.cache") { f ->
                val w = watch.await()
                withContext(Dispatchers.IO) { w.reloadCache(f) }
            }
        }
    }

    internal fun setVisible(on: Boolean) {
        if (visible == on) return
        visible = on
        current?.shown(on)
        if (!closed) report(onScreen = on)
    }

    internal fun opened(opened: PageWatch) = postMain {
        if (closed) {
            opened.stop()
        } else {
            opened.shown(visible)
            current = opened
            watch.complete(opened)
            report(onScreen = visible)
        }
    }

    internal fun failOpen(cause: Throwable) {
        watch.completeExceptionally(cause)
    }

    internal fun close() {
        closed = true
        watch.completeExceptionally(IllegalStateException("page watch closed"))
        current?.stop()
        report(onScreen = false)
    }

    private fun show(snapshot: PageSnapshot) {
        if (closed) return
        val next = snapshot.status
        status = next
        if (next is PageStatus.Ready) {
            val content = snapshot.content
            if (content != null) {
                val fresh = extract(content)
                if (fresh != null) {
                    data = fresh
                    dataAt = next.updatedAt
                    cacheKey?.let { PageMemoryCache.put(it, fresh as Any, next.updatedAt) }
                    // A fetch caches the semester list when there was none.
                    if (SemesterChoice.semesters == null) scope.launch { SemesterChoice.readCache(next.flow) }
                } else {
                    Log.warn("ui.$id", "unexpected page content: ${content::class.simpleName}", next.flow)
                }
            }
        } else {
            cacheKey?.let { PageMemoryCache.remove(it) }
        }
        state = stateOf(next)
        report(onScreen = visible)
        val problem = problemIn(next)
        // No pick (any more): SemesterChoice.selected turns null and the app shows the picker.
        if (problem != lastProblem && problem?.kind == ProblemKind.SEMESTER_NEEDED) scope.launch { SemesterChoice.readCache(problem.flow) }
        lastProblem = problem
    }

    private fun stateOf(status: PageStatus): PageState<T> = when (status) {
        is PageStatus.Loading -> PageState.Loading(status.waiting)
        is PageStatus.Failed -> PageState.Failed(status.problem)
        is PageStatus.Ready -> {
            val shown = data
            val at = dataAt
            if (shown != null && at != null) PageState.Ready(shown, at, status.activity) else state
        }
    }

    internal fun report(onScreen: Boolean) {
        val s = state
        val ready = status as? PageStatus.Ready
        StateRegistry.report(
            "page.$id",
            mapOf(
                "kind" to s.kindName(),
                "updatedAt" to (s as? PageState.Ready)?.updatedAt,
                "refreshing" to ((s as? PageState.Ready)?.activity is PageActivity.Refreshing),
                "fetching" to s.fetching,
                "waiting" to (((s as? PageState.Ready)?.activity as? PageActivity.Refreshing)?.waiting ?: (s as? PageState.Loading)?.waiting),
                "count" to ready?.count,
                "problem" to s.problem()?.kind?.name,
                "problemFlow" to s.problem()?.flow,
                "onScreen" to onScreen,
            ),
        )
    }
}

@PublishedApi
internal fun PageContent.payload(): Any = when (this) {
    is PageContent.Attendance -> data
    is PageContent.AttendanceDetail -> data
    is PageContent.Timetable -> data
    is PageContent.Calendar -> data
    is PageContent.Marks -> data
    is PageContent.Exams -> data
    is PageContent.Grades -> data
    is PageContent.GradeHistory -> data
    is PageContent.Profile -> data
    is PageContent.Faculty -> data
    is PageContent.GeneralOuting -> data
    is PageContent.VacationOuting -> data
    is PageContent.WeekendOuting -> data
    is PageContent.Biometric -> data
    is PageContent.CoursePage -> data
    is PageContent.CourseView -> data
    is PageContent.Script -> json
}

private fun problemIn(status: PageStatus): Problem? = when (status) {
    is PageStatus.Failed -> status.problem
    is PageStatus.Ready -> (status.activity as? PageActivity.Stale)?.problem
    is PageStatus.Loading -> null
}

private fun PageState<*>.kindName() = when (this) {
    is PageState.Loading -> "Loading"
    is PageState.Ready -> "Ready"
    is PageState.Failed -> "Failed"
}

private fun PageState<*>.problem() = when (this) {
    is PageState.Ready -> (activity as? PageActivity.Stale)?.problem
    is PageState.Failed -> problem
    is PageState.Loading -> null
}

internal val PageState<*>.fetching: Boolean
    get() = this is PageState.Loading || (this as? PageState.Ready)?.activity is PageActivity.Refreshing

/**
 * The page [page] (its id is the log src `ui.<id>` and flows `<id>.open` / `<id>.refresh`): Rust
 * reads the cached copy first, then fetches when nothing is saved; with Auto Refresh on
 * ([Settings.autoRefresh]) also when the page was not fetched yet in this process, and when the
 * data is older than [TunableKey.PAGE_MAX_AGE] (6 h; on open or when the app comes back). Fetches
 * outlive the screen: one shown again while its fetch runs or waits joins it, or, when it just
 * finished, shows its saved copy with no second request. [item] tells apart pages of one id (a
 * course's history: its key; see [PageId]).
 */
@Composable
inline fun <reified T> rememberPage(page: PageId, item: String = ""): PageHandle<T> =
    rememberPageHandle(page, item) { it.payload() as? T }

@PublishedApi
@Composable
internal fun <T> rememberPageHandle(page: PageId, item: String, extract: (PageContent) -> T?): PageHandle<T> {
    val scope = rememberCoroutineScope()
    // A new watch per semester: picking another one reads that semester's cache and fetches it.
    val semester = SemesterChoice.selected
    val visible = LocalPageVisible.current
    val handle = remember(page, item, semester) {
        val key = PageCacheKey(page, item, semester)
        val cached = PageMemoryCache.get(key)
        @Suppress("UNCHECKED_CAST")
        val initial = cached?.data as? T
        PageHandle(pageIdName(page), scope, key, initial, if (initial != null) cached.updatedAt else null, extract)
    }
    SideEffect { handle.setVisible(visible) }
    DisposableEffect(handle) {
        // Not cancelled with the screen: a watch opened late is closed at once ([PageHandle.opened]).
        AppScope.launch {
            attempt {
                flow("${handle.id}.open") { f ->
                    val core = AppCore.await()
                    handle.opened(withContext(Dispatchers.IO) { core.pageWatch(f, page, item, handle) })
                }
            }.onFailure {
                handle.failOpen(it)
                Log.warn("ui.${handle.id}", "not watched: ${it::class.simpleName}")
            }
        }
        onDispose { handle.close() }
    }
    return handle
}

/**
 * The OTP prompt Rust opens when a sign-in the student watches wants the emailed code (Rust's
 * `otp.rs`): the calls wait there for its outcome, so nothing here retries. The login feature's
 * sheet shows [challenge] while it is set; a code accepted anywhere (the sheet, auto-fill,
 * another route) closes it from Rust, and [cancel] closes it for the student.
 */
object OtpPrompt {
    /** The prompt the student closed: hidden at once, before Rust hears. */
    private val dismissed = MutableStateFlow<ULong?>(null)

    val challenge: StateFlow<OtpChallenge?> =
        combine(AppStore.flow, dismissed) { view, closed -> view.otp?.takeIf { it.id != closed } }
            .stateIn(AppScope, SharingStarted.Eagerly, AppStore.flow.value.otp)

    val pending: Boolean get() = challenge.value != null

    private val reopens = MutableSharedFlow<Unit>(extraBufferCapacity = 1)

    /** Asks the minimised prompt to open again (Activity's "Enter code"); the sheet listens. */
    val reopened: SharedFlow<Unit> = reopens.asSharedFlow()

    fun reopen() {
        reopens.tryEmit(Unit)
    }

    /**
     * Waits for the code of the sign-in that asked for it (the Account page's `NeedsOtp`): opens
     * the prompt; true once VTOP accepted the code, false when the student closed
     * it or it failed otherwise (in the log).
     */
    suspend fun await(flow: String): Boolean = attempt { withContext(Dispatchers.IO) { AppCore.await().awaitOtp(flow) } }.isSuccess

    /**
     * The student dismissed the prompt: no fetch again (pull or the refresh button retries). Rust
     * drops the pending challenge, so that retry signs in afresh and VTOP mails a new code.
     */
    fun cancel() {
        dismissed.value = AppStore.flow.value.otp?.id
        // Outlives the prompt, which closes as soon as it is cancelled.
        AppScope.launch {
            // A failure (signed out meanwhile, or nothing pending) is in the log already.
            attempt { coreFlow("otp.cancel", Core::cancelOtp) }
        }
    }
}

/**
 * Class histories fetched again in the background (`Core.historiesRefresh`: one batch at a time,
 * a failure only logs): the attendance screen's that no longer match their summary and the
 * timetable's held classes not posted yet.
 */
object Histories {
    val arrived = mutableStateMapOf<String, Int>()

    internal fun clear() {
        arrived.clear()
        PageMemoryCache.clear()
        TimetablePrefetch.clear()
    }

    /**
     * Flow `<src>.histories` (log src `ui.<src>`): fetches the course keys [due] lists; how many
     * arrived. With [semester], each course is tried at most once per 15 minutes in it.
     */
    suspend fun sync(src: String, semester: String? = null, due: (Core, String) -> List<String>): Int = flow("$src.histories") { id ->
        val got = offMain("ui.$src", "histories", id) { AppCore.await().let { core -> core.historiesRefresh(id, src, semester, due(core, id)) } } ?: return@flow 0
        withContext(Dispatchers.Main) { got.forEach { arrived[it] = (arrived[it] ?: 0) + 1 } }
        got.size
    }
}
