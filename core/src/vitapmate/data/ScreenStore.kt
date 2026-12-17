package vitapmate.data

import androidx.compose.runtime.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.HostEffect
import vitapmate.core.Kv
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
    fun slot(slot: UiSlot): List<UiElement> = children.filter { it.node.slot == slot }
}

sealed interface ApplyResult {
    data class Applied(val tree: UiTreeState) : ApplyResult

    /** The frame does not follow this tree: only a full one can be drawn next. */
    data object NeedsResync : ApplyResult
}

/** A scripted screen as of [rev]. Frames come as patches to the one before; [apply] never changes this tree. */
@Immutable
class UiTreeState private constructor(
    val rev: UInt,
    val root: UiElement?,
    private val nodes: Map<UInt, UiNode>,
    private val edges: Map<UInt, List<UInt>>,
    private val elements: Map<UInt, UiElement>,
) {
    constructor() : this(0u, null, emptyMap(), emptyMap(), emptyMap())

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
        return ApplyResult.Applied(UiTreeState(frame.rev, root, nodes, edges, elements))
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

/**
 * A scripted screen ([rememberScriptScreen]): Rust runs it and pushes [UiFrame]s, this holds the
 * [tree] they make and sends what the student does back. Calls into Rust run off the main thread,
 * one at a time and in order; state changes on the main thread.
 */
@Stable
class ScreenStore internal constructor(
    val screenId: String,
    private val params: List<Kv>,
    private val onEffect: ScreenStore.(HostEffect) -> Unit,
) {
    var tree: UiTreeState by mutableStateOf(UiTreeState())
        private set

    /** What went wrong last, until the screen draws again. With a [tree], that is still its last good one. */
    var error: ScriptUiError? by mutableStateOf(null)
        private set

    private val src = "ui.$screenId"

    // Fair: calls run in the order the main thread made them.
    private val calls = Mutex()

    // Main thread only.
    private var mount: Mount? = null
    private var visible = true

    /** One mount of the screen. Its first frames may come before [id] is known, and late ones after it was replaced. */
    private inner class Mount : UiListener {
        var id: ULong? = null
        var resyncing = false

        override fun onFrame(frame: UiFrame) = whileMounted { show(this, frame) }

        override fun onEffect(effect: HostEffect) = whileMounted { this@ScreenStore.onEffect.invoke(this@ScreenStore, effect) }

        override fun onError(mountId: ULong, error: ScriptUiError) = whileMounted { fail(error) }

        private fun whileMounted(block: () -> Unit) = postMain { if (mount === this) block() }
    }

    internal fun open() = remount {}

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

    private fun show(from: Mount, frame: UiFrame) {
        when (val result = tree.apply(frame)) {
            is ApplyResult.Applied -> {
                tree = result.tree
                error = null
                from.resyncing = false
                report()
            }
            ApplyResult.NeedsResync -> when {
                // Asking again would only bring the same one.
                frame.baseRev == 0u -> {
                    from.resyncing = false
                    fail(ScriptUiError(frame.mountId, screenId, "This screen couldn't be displayed.", "full frame ${frame.rev} has no tree"))
                }
                !from.resyncing -> {
                    from.resyncing = true
                    Log.info(src, "frame ${frame.rev} on ${frame.baseRev}, shown ${tree.rev}: resync")
                    call("resync") { core, _ -> core.resyncScreen(frame.mountId) }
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
        mapOf("rev" to tree.rev.toInt(), "nodes" to tree.size, "error" to error?.message, "onScreen" to visible),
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
