package vitapmate.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.runtime.*
import kotlinx.coroutines.launch

/**
 * A selection pill's edges in slots (0 = the first slot's leading edge). They ride a live
 * position, stretching as they go: the leading edge on a stiff spring, the trailing one softer,
 * like the nav bar's scrub.
 */
@Stable
class PillEdges internal constructor(start: Float) {
    val left = Animatable(start)
    val right = Animatable(start + 1f)

    /** How much of slot [index] the pill covers right now (0 to 1): its ink inverts as the pill passes. */
    fun covered(index: Int): Float = (minOf(right.value, index + 1f) - maxOf(left.value, index.toFloat())).coerceIn(0f, 1f)
}

/** A [PillEdges] that follows [position] (in slots), such as a pager's current page plus its offset. */
@Composable
fun rememberPillEdges(position: () -> Float): PillEdges {
    val at by rememberUpdatedState(position)
    val edges = remember { PillEdges(at()) }
    // Every frame of a swipe retargets the springs, so the pill follows the finger, not the settle.
    LaunchedEffect(edges) {
        snapshotFlow { at() }.collect { p ->
            val forward = p > edges.left.value
            launch { edges.left.animateTo(p, if (forward) PillTrail else PillLead) }
            launch { edges.right.animateTo(p + 1f, if (forward) PillLead else PillTrail) }
        }
    }
    return edges
}

/** The pill's leading edge: quick to the new slot. */
private val PillLead = spring<Float>(dampingRatio = 0.8f, stiffness = 900f)

/** The trailing edge: softer, so the pill stretches and then catches up. */
private val PillTrail = spring<Float>(dampingRatio = 0.9f, stiffness = 380f)
