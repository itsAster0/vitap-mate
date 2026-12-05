package vitapmate.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.runtime.*
import kotlinx.coroutines.launch

@Stable
class PillEdges internal constructor(start: Float) {
    val left = Animatable(start)
    val right = Animatable(start + 1f)

    fun covered(index: Int): Float = (minOf(right.value, index + 1f) - maxOf(left.value, index.toFloat())).coerceIn(0f, 1f)
}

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

private val PillLead = spring<Float>(dampingRatio = 0.8f, stiffness = 900f)

private val PillTrail = spring<Float>(dampingRatio = 0.9f, stiffness = 380f)
