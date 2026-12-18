package vitapmate.data

import androidx.compose.runtime.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.HostEffect
import vitapmate.core.Kv
import vitapmate.core.ScriptPageStatus
import vitapmate.core.ScriptUiError
import vitapmate.core.UiEvent
import vitapmate.core.UiFrame
import vitapmate.core.UiListener
import vitapmate.core.UiNode
import vitapmate.core.UiOp
import vitapmate.core.UiSlot
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow
import vitapmate.platform.postMain

/**
 * A node with its children, in order. Equal only to itself: a frame keeps the element of every
 * subtree it leaves alone, so Compose skips those.
 */
@Immutable
class UiElement(val id: UInt, val node: UiNode, val children: List<UiElement>) {
    // Sorted once as the element is linked, not on every draw; most hold only content, and share the list.
    private val slots: Array<List<UiElement>> = if (children.all { it.node.slot == UiSlot.CONTENT }) {
        Array(UiSlot.entries.size) { if (it == UiSlot.CONTENT.ordinal) children else emptyList() }
    } else {
        Array(UiSlot.entries.size) { i -> children.filter { it.node.slot.ordinal == i } }
    }

    fun slot(slot: UiSlot): List<UiElement> = slots[slot.ordinal]
}

/**
 * Whether to ask Rust for the whole tree again: once for a run of frames that do not follow, as the
 * full one answers them all. An ask that failed brings no full frame, so the next such frame asks again.
 * Main thread only.
 */
internal class Resync {
    var asking = false
        private set

    /** A frame did not follow: true when this is the one to ask on. */
    fun shouldAsk(): Boolean = !asking.also { asking = true }

    fun failed() {
        asking = false
    }

    fun caughtUp() {
        asking = false
    }
}

sealed interface ApplyResult {
    data class Applied(val tree: UiTreeState) : ApplyResult

    /** The frame does not follow this tree: only a full one can be drawn next. */
    data object NeedsResync : ApplyResult
}

/**
 * A scripted screen as of [rev]. Frames come as patches to the one before; [apply] never changes this tree.
 * [pageStatuses] are the pages the screen follows, by name, as Rust saw them with this frame.
 */
@Immutable
class UiTreeState private constructor(
    val rev: UInt,
    val root: UiElement?,
    val pageStatuses: Map<String, ScriptPageStatus>,
    private val nodes: Map<UInt, UiNode>,
    private val edges: Map<UInt, List<UInt>>,
    private val elements: Map<UInt, UiElement>,
) {
    constructor() : this(0u, null, emptyMap(), emptyMap(), emptyMap(), emptyMap())

    val size: Int get() = elements.size

    operator fun get(id: UInt): UiElement? = elements[id]

    fun children(id: UInt): List<UiElement> = elements[id]?.children.orEmpty()

    @OptIn(ExperimentalUnsignedTypes::class)
    fun apply(frame: UiFrame): ApplyResult {
        val full = frame.baseRev == 0u
        if (!full && frame.baseRev != rev) return ApplyResult.NeedsResync
        val nodes = if (full) HashMap() else HashMap(nodes)
        val edges = if (full) HashMap() else HashMap(edges)
        frame.ops.forEach { op ->
            when (op) {
                is UiOp.Put -> nodes[op.id] = op.node
                is UiOp.Children -> edges[op.id] = op.ids.toList()
                is UiOp.Remove -> {
                    nodes.remove(op.id)
                    edges.remove(op.id)
                }
            }
        }
        val elements = HashMap<UInt, UiElement>(nodes.size)
        val root = link(frame.root, nodes, edges, elements, HashSet()) ?: return ApplyResult.NeedsResync
        // Rust sends every followed page with each frame; a patch without any leaves them as they were.
        val statuses = if (full || frame.pageStatuses.isNotEmpty()) frame.pageStatuses.associateBy { it.page } else pageStatuses
        return ApplyResult.Applied(UiTreeState(frame.rev, root, statuses, nodes, edges, elements))
    }

    /** The element of [id], the one this tree has when nothing under it changed; null when a node is missing or holds itself. */
    private fun link(id: UInt, nodes: Map<UInt, UiNode>, edges: Map<UInt, List<UInt>>, done: HashMap<UInt, UiElement>, open: HashSet<UInt>): UiElement? {
        done[id]?.let { return it }
        val node = nodes[id] ?: return null
        if (!open.add(id)) return null
        val children = edges[id].orEmpty().map { link(it, nodes, edges, done, open) ?: return null }
        open.remove(id)
        val before = elements[id]
        val same = before != null && before.node == node && before.children.size == children.size &&
            children.indices.all { before.children[it] === children[it] }
        return (if (same) before else UiElement(id, node, children)).also { done[id] = it }
    }
}

/** Where a list or scroll of a screen was: the first item shown and how far into it, or pixels for a plain scroll. */
@Immutable
data class ScrollPosition(val index: Int = 0, val offset: Int = 0)

/**
 * The scroll of each list and scrolling column of one screen, by its node's key. A patch keeps the
 * composables and so their scroll; this keeps it over a reload or safe mode too, which start the
 * tree again. Main thread only.
 */
@Stable
class ScrollPositions {
    private val saved = HashMap<String, ScrollPosition>()

    operator fun get(key: String): ScrollPosition = saved[key] ?: ScrollPosition()

    operator fun set(key: String, position: ScrollPosition) {
        if (position == ScrollPosition()) saved.remove(key) else saved[key] = position
    }
}

/**
 * A scripted screen ([rememberScriptScreen]): Rust runs it and pushes [UiFrame]s, this holds the
 * [tree] they make and sends what the student does back. Calls into Rust run off the main thread,
 * one at a time and in order; frames are applied off it too, in order, and only the finished tree
 * is handed to the main thread, where state changes.
 */
@Stable
class ScreenStore internal constructor(
    val screenId: String,
    private val params: List<Kv>,
    private val onEffect: ScreenStore.(HostEffect) -> Unit,
) {
    var tree: UiTreeState by mutableStateOf(UiTreeState())
        private set

    /** The pages the screen follows, by name: what its `Page` shows while they load or fail. */
    val pageStatuses: Map<String, ScriptPageStatus> get() = tree.pageStatuses

    val scroll = ScrollPositions()

    /** What went wrong last, until the screen draws again. With a [tree], that is still its last good one. */
    var error: ScriptUiError? by mutableStateOf(null)
        private set

    private val src = "ui.$screenId"

    // Fair: calls run in the order the main thread made them.
    private val calls = Mutex()

    // Frames of every mount, in the order Rust sent them; [applier] links them into trees.
    private val frames = Channel<Pair<Mount, UiFrame>>(Channel.UNLIMITED)

    // Main thread only.
    private var mount: Mount? = null
    private var visible = true
    private var applier: Job? = null

    /** One mount of the screen. Its first frames may come before [id] is known, and late ones after it was replaced. */
    private inner class Mount : UiListener {
        var id: ULong? = null
        val resync = Resync()

        // A closed store takes no more frames, and has nobody to show them to.
        override fun onFrame(frame: UiFrame) {
            frames.trySend(this to frame)
        }

        override fun onEffect(effect: HostEffect) = whileMounted { this@ScreenStore.onEffect.invoke(this@ScreenStore, effect) }

        override fun onError(mountId: ULong, error: ScriptUiError) = whileMounted { fail(error) }

        private fun whileMounted(block: () -> Unit) = postMain { if (mount === this) block() }
    }

    internal fun open() {
        if (applier == null) applier = AppScope.launch(Dispatchers.Default) { applyFrames() }
        remount {}
    }

    /**
     * Applies frames as they come, off the main thread: copying the maps and linking a big tree takes
     * a while. Each mount starts from an empty tree, as [remount] does on the main thread.
     */
    private suspend fun applyFrames() {
        var on: Mount? = null
        var base = UiTreeState()
        for ((from, frame) in frames) {
            if (from !== on) {
                on = from
                base = UiTreeState()
            }
            val result = base.apply(frame)
            if (result is ApplyResult.Applied) base = result.tree
            postMain { if (mount === from) show(from, frame, result) }
        }
    }

    fun reload() = remount {}

    /** Opens the screen again as it came with the app, without what was downloaded since. */
    fun enterSafeMode() = remount { it.setScriptSafeMode(true) }

    fun send(event: UiEvent) {
        val to = mount ?: return
        call(event.flowName()) { core, flow -> to.id?.let { core.sendUiEvent(flow, it, event) } }
    }

    internal fun setVisible(on: Boolean) {
        if (visible == on) return
        visible = on
        val to = mount ?: return
        call("visible") { core, _ -> to.id?.let { core.setScreenVisible(it, on) } }
        report()
    }

    internal fun close() {
        drop()
        frames.close()
        applier = null
        StateRegistry.remove("screen.$screenId")
    }

    private fun drop() {
        val old = mount ?: return
        mount = null
        call("close") { core, _ -> old.id?.let(core::unmountScreen) }
    }

    private fun remount(before: (Core) -> Unit) {
        drop()
        tree = UiTreeState()
        error = null
        val new = Mount()
        mount = new
        call("open", onFailure = { if (mount === new) fail(ScriptUiError(0u, screenId, "This screen couldn't be displayed.", it.toString())) }) { core, flow ->
            before(core)
            val id = core.mountScreen(flow, screenId, params, new)
            new.id = id
            // Rust takes a new mount as visible.
            if (!withContext(Dispatchers.Main) { visible }) core.setScreenVisible(id, false)
        }
        report()
    }

    private fun show(from: Mount, frame: UiFrame, result: ApplyResult) {
        when (result) {
            is ApplyResult.Applied -> {
                tree = result.tree
                error = null
                from.resync.caughtUp()
                report()
            }
            ApplyResult.NeedsResync -> when {
                // Asking again would only bring the same one.
                frame.baseRev == 0u -> {
                    from.resync.caughtUp()
                    fail(ScriptUiError(frame.mountId, screenId, "This screen couldn't be displayed.", "full frame ${frame.rev} has no tree"))
                }
                from.resync.shouldAsk() -> {
                    Log.info(src, "frame ${frame.rev} on ${frame.baseRev}, shown ${tree.rev}: resync")
                    call("resync", onFailure = { from.resync.failed() }) { core, _ -> core.resyncScreen(frame.mountId) }
                }
            }
        }
    }

    private fun fail(problem: ScriptUiError) {
        Log.warn(src, "script error: ${problem.message}", fields = mapOf("trace" to problem.trace.orEmpty().take(400)))
        error = problem
        report()
    }

    /** [block] in a flow `<screenId>.<name>`, once the calls before it are done. Outlives the screen, so it is always unmounted. */
    private fun call(name: String, onFailure: (Throwable) -> Unit = {}, block: suspend (Core, String) -> Unit) {
        AppScope.launch {
            calls.withLock {
                // The flow has logged the failure.
                attempt {
                    flow("$screenId.$name") { f ->
                        val core = AppCore.await()
                        withContext(Dispatchers.IO) { block(core, f) }
                    }
                }.onFailure(onFailure)
            }
        }
    }

    private fun report() = StateRegistry.report(
        "screen.$screenId",
        mapOf(
            "rev" to tree.rev.toInt(),
            "nodes" to tree.size,
            "pages" to tree.pageStatuses.values.joinToString { "${it.page}:${it.phase.name.lowercase()}" },
            "error" to error?.message,
            "onScreen" to visible,
        ),
    )
}

private fun UiEvent.flowName(): String = when (this) {
    is UiEvent.Action -> action.name
    is UiEvent.Text -> action.name
    is UiEvent.Number -> action.name
    is UiEvent.Toggle -> action.name
    is UiEvent.Select -> action.name
    is UiEvent.EffectDone -> "effect_done"
    UiEvent.Refresh -> "pull"
}

/**
 * The scripted screen [screenId], mounted while this is composed. [onEffect] does what it asks of the
 * app, on the main thread, and can answer with [ScreenStore.send].
 */
@Composable
fun rememberScriptScreen(screenId: String, params: List<Kv> = emptyList(), onEffect: ScreenStore.(HostEffect) -> Unit): ScreenStore {
    val effect by rememberUpdatedState(onEffect)
    val visible = LocalPageVisible.current
    val store = remember(screenId, params) { ScreenStore(screenId, params) { effect(this, it) } }
    SideEffect { store.setVisible(visible) }
    DisposableEffect(store) {
        store.open()
        onDispose { store.close() }
    }
    return store
}
