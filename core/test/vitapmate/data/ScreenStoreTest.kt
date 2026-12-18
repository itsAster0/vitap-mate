package vitapmate.data

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotSame
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import vitapmate.core.Gap
import vitapmate.core.ScriptPagePhase
import vitapmate.core.ScriptPageStatus
import vitapmate.core.UiAlign
import vitapmate.core.UiFrame
import vitapmate.core.UiNode
import vitapmate.core.UiNodeKind
import vitapmate.core.UiOp
import vitapmate.core.UiSlot

@OptIn(ExperimentalUnsignedTypes::class)
class ScreenStoreTest {
    private fun column(key: String = "", slot: UiSlot = UiSlot.CONTENT) = UiNode(key, slot, false, null, null, null, UiNodeKind.Column(Gap.NONE, null, null, UiAlign.START, null))

    private fun header(title: String, slot: UiSlot = UiSlot.CONTENT) = UiNode(title, slot, false, null, null, null, UiNodeKind.SectionHeader(title, false))

    private fun put(id: Int, node: UiNode) = UiOp.Put(id.toUInt(), node)

    private fun children(id: Int, vararg ids: Int) = UiOp.Children(id.toUInt(), UIntArray(ids.size) { ids[it].toUInt() })

    private fun remove(id: Int) = UiOp.Remove(id.toUInt())

    private fun frame(rev: Int, base: Int, vararg ops: UiOp, root: Int = 1, pages: List<ScriptPageStatus> = emptyList()) =
        UiFrame(7u, rev.toUInt(), base.toUInt(), root.toUInt(), ops.toList(), pages)

    private fun status(page: String, phase: ScriptPagePhase, at: Long? = null) = ScriptPageStatus(page, phase, at, false, null, null)

    private fun UiTreeState.applied(frame: UiFrame): UiTreeState = assertIs<ApplyResult.Applied>(apply(frame)).tree

    private fun UiTreeState.titles(id: Int): List<String> = children(id.toUInt()).map { (it.node.kind as? UiNodeKind.SectionHeader)?.title ?: it.node.key }

    /** 1 holds a, b (2, 3) and a column (4) that holds c (5). */
    private val first = UiTreeState().applied(
        // Ops come in any order.
        frame(1, 0, children(1, 2, 3, 4), put(5, header("c")), put(1, column()), children(4, 5), put(2, header("a")), put(3, header("b")), put(4, column("box"))),
    )

    @Test
    fun `a full frame builds the tree`() {
        assertEquals(1u, first.rev)
        assertEquals(1u, first.root?.id)
        assertEquals(listOf("a", "b", "box"), first.titles(1))
        assertEquals(listOf("c"), first.titles(4))
        assertEquals(5, first.size)
    }

    @Test
    fun `a full frame leaves nothing of the tree before`() {
        val next = first.applied(frame(9, 0, put(8, column()), put(2, header("new")), children(8, 2), root = 8))
        assertEquals(9u, next.rev)
        assertEquals(listOf("new"), next.titles(8))
        assertEquals(2, next.size)
        assertNull(next[4u])
    }

    @Test
    fun `put replaces a node and keeps its children`() {
        val next = first.applied(frame(2, 1, put(4, column("renamed"))))
        assertEquals("renamed", next[4u]?.node?.key)
        assertEquals(listOf("c"), next.titles(4))
        assertEquals("box", first[4u]?.node?.key)
    }

    @Test
    fun `children adds and reorders`() {
        val next = first.applied(frame(2, 1, put(6, header("d")), children(1, 6, 3, 2, 4)))
        assertEquals(listOf("d", "b", "a", "box"), next.titles(1))
        assertEquals(listOf("a", "b", "box"), first.titles(1))
    }

    @Test
    fun `remove drops nodes with their children`() {
        val next = first.applied(frame(2, 1, children(1, 2, 3), remove(4), remove(5)))
        assertEquals(listOf("a", "b"), next.titles(1))
        assertNull(next[4u])
        assertNull(next[5u])
        // An id used again starts with no children.
        val reused = next.applied(frame(3, 2, put(4, column()), children(1, 2, 3, 4)))
        assertEquals(emptyList(), reused.children(4u))
    }

    @Test
    fun `a patch keeps the elements it does not touch`() {
        val next = first.applied(frame(2, 1, put(2, header("a2"))))
        assertNotSame(first.root, next.root)
        assertNotSame(first[2u], next[2u])
        assertSame(first[3u], next[3u])
        assertSame(first[4u], next[4u])
        val deep = first.applied(frame(2, 1, put(5, header("c2"))))
        assertNotSame(first[4u], deep[4u])
        assertSame(first[2u], deep[2u])
        // A full frame with the same screen redraws nothing.
        val resent = first.applied(
            frame(1, 0, put(1, column()), children(1, 2, 3, 4), put(2, header("a")), put(3, header("b")), put(4, column("box")), children(4, 5), put(5, header("c"))),
        )
        assertSame(first.root, resent.root)
    }

    @Test
    fun `only the next patch applies`() {
        val patch = frame(2, 1, put(2, header("a2")))
        assertIs<ApplyResult.NeedsResync>(UiTreeState().apply(patch))
        val second = first.applied(patch)
        // The same one twice, one from before, and one after a gap.
        listOf(patch, frame(1, 5, put(2, header("old"))), frame(5, 4, put(2, header("later")))).forEach {
            assertIs<ApplyResult.NeedsResync>(second.apply(it))
        }
        // A full frame catches up from anywhere, also with the revision shown.
        assertEquals(2u, second.applied(frame(2, 0, put(1, column()))).rev)
        assertEquals(listOf("a2", "b", "box"), second.titles(1))
    }

    @Test
    fun `a frame that does not add up needs a resync`() {
        listOf(
            frame(2, 1, remove(2)),
            frame(2, 1, children(1, 2, 99)),
            frame(2, 1, root = 99),
            frame(2, 1, children(4, 1)),
        ).forEach { assertIs<ApplyResult.NeedsResync>(first.apply(it)) }
        assertIs<ApplyResult.NeedsResync>(UiTreeState().apply(frame(1, 0)))
    }

    @Test
    fun `children are found by slot`() {
        val tree = UiTreeState().applied(
            frame(
                1, 0,
                put(1, column()),
                put(2, header("lead", UiSlot.LEAD)),
                put(3, header("one")),
                put(4, header("end", UiSlot.TRAILING)),
                put(5, header("two")),
                children(1, 2, 3, 4, 5),
            ),
        )
        val root = tree.root!!
        fun titles(slot: UiSlot) = root.slot(slot).map { it.node.key }
        assertEquals(listOf("one", "two"), titles(UiSlot.CONTENT))
        assertEquals(listOf("lead"), titles(UiSlot.LEAD))
        assertEquals(listOf("end"), titles(UiSlot.TRAILING))
        assertEquals(emptyList(), titles(UiSlot.BELOW))
        assertEquals(emptyList(), tree.children(42u))
    }

    @Test
    fun `page statuses come with the frames`() {
        val loading = first.applied(frame(2, 1, pages = listOf(status("marks", ScriptPagePhase.LOADING), status("exams", ScriptPagePhase.LOADING))))
        assertEquals(setOf("marks", "exams"), loading.pageStatuses.keys)
        assertEquals(emptyMap(), first.pageStatuses)
        // Rust sends every page it follows: one left out is no longer followed.
        val ready = loading.applied(frame(3, 2, pages = listOf(status("marks", ScriptPagePhase.READY, 1_000))))
        assertEquals(ScriptPagePhase.READY, ready.pageStatuses["marks"]?.phase)
        assertEquals(1_000L, ready.pageStatuses["marks"]?.updatedAtMs)
        assertNull(ready.pageStatuses["exams"])
        // A patch with none leaves them; a full frame with none has no pages.
        assertSame(ready.pageStatuses, ready.applied(frame(4, 3, put(2, header("a2")))).pageStatuses)
        assertEquals(emptyMap(), ready.applied(frame(4, 0, put(1, column()))).pageStatuses)
        // A frame that needs a resync changes nothing, statuses included.
        assertIs<ApplyResult.NeedsResync>(ready.apply(frame(9, 7, pages = listOf(status("marks", ScriptPagePhase.FAILED)))))
        assertEquals(ScriptPagePhase.READY, ready.pageStatuses["marks"]?.phase)
    }

    @Test
    fun `slots are sorted once and content shares the children`() {
        val root = first.root!!
        assertSame(root.children, root.slot(UiSlot.CONTENT))
        assertSame(root.slot(UiSlot.LEAD), root.slot(UiSlot.LEAD))
    }

    @Test
    fun `a resync asks once per gap and again after one that failed`() {
        val resync = Resync()
        assertTrue(resync.shouldAsk())
        // More frames out of order while the full one is on its way.
        assertFalse(resync.shouldAsk())
        assertFalse(resync.shouldAsk())
        // It never came: the next frame out of order asks again, so patches are not frozen.
        resync.failed()
        assertTrue(resync.shouldAsk())
        resync.caughtUp()
        assertFalse(resync.asking)
        assertTrue(resync.shouldAsk())
    }
}
