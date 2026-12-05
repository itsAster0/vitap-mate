package vitapmate.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.PointerInputModifierNode
import androidx.compose.ui.node.invalidatePlacement
import androidx.compose.ui.platform.InspectorInfo
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntSize
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * Ripple-free tap with spring press-bounce (0.97, plus optional [pressedScale]).
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Modifier.tappable(
    onPress: (() -> Unit)?,
    label: String? = null,
    role: Role? = null,
    haptic: Boolean = false,
    pressedScale: Float = 1f,
    interaction: MutableInteractionSource? = null,
): Modifier {
    if (onPress == null) {
        return clickable(interaction, null, enabled = false, onClickLabel = label, role = role) {}
    }
    val view = if (haptic) LocalView.current else null
    val spring = MaterialTheme.motionScheme.fastSpatialSpec<Float>()
    return then(PressScaleElement(0.97f * pressedScale, spring, interaction))
        .clickable(interaction, null, enabled = true, onClickLabel = label, role = role) {
            if (view != null) Haptics(view).tick()
            onPress()
        }
}

private data class PressScaleElement(
    val targetScale: Float,
    val spring: FiniteAnimationSpec<Float>,
    val interaction: MutableInteractionSource?,
) : ModifierNodeElement<PressScaleNode>() {
    override fun create() = PressScaleNode(targetScale, spring, interaction)

    override fun update(node: PressScaleNode) {
        node.update(targetScale, spring, interaction)
    }

    override fun InspectorInfo.inspectableProperties() {
        name = "tappableScale"
        properties["targetScale"] = targetScale
    }
}

private class PressScaleNode(
    private var targetScale: Float,
    private var spring: FiniteAnimationSpec<Float>,
    private var interaction: MutableInteractionSource?,
) : Modifier.Node(), LayoutModifierNode, PointerInputModifierNode {
    private var scaleAnim: Animatable<Float, AnimationVector1D>? = null
    private var animActive = false
    private var pressed = false
    private var animJob: Job? = null
    private var collectJob: Job? = null

    fun update(targetScale: Float, spring: FiniteAnimationSpec<Float>, interaction: MutableInteractionSource?) {
        val interactionChanged = this.interaction != interaction
        this.targetScale = targetScale
        this.spring = spring
        this.interaction = interaction
        if (interactionChanged && isAttached) {
            startCollectingIfNeeded()
        }
    }

    override fun onAttach() {
        startCollectingIfNeeded()
    }

    override fun onDetach() {
        collectJob?.cancel()
        collectJob = null
        animJob?.cancel()
        animJob = null
        pressed = false
        animActive = false
        scaleAnim = null
    }

    private fun startCollectingIfNeeded() {
        collectJob?.cancel()
        collectJob = null
        val source = interaction ?: return
        collectJob = coroutineScope.launch {
            val active = mutableListOf<PressInteraction.Press>()
            source.interactions.collect { item ->
                when (item) {
                    is PressInteraction.Press -> active.add(item)
                    is PressInteraction.Release -> active.remove(item.press)
                    is PressInteraction.Cancel -> active.remove(item.press)
                }
                setPressed(active.isNotEmpty())
            }
        }
    }

    private fun setPressed(next: Boolean) {
        if (pressed == next || !isAttached) return
        pressed = next
        val anim = scaleAnim ?: Animatable(1f).also { scaleAnim = it }
        if (!animActive) {
            animActive = true
            invalidatePlacement()
        }
        val goal = if (next) targetScale else 1f
        animJob?.cancel()
        animJob = coroutineScope.launch {
            anim.animateTo(goal, spring)
            if (!pressed) {
                animActive = false
                invalidatePlacement()
            }
        }
    }

    override fun onPointerEvent(pointerEvent: PointerEvent, pass: PointerEventPass, bounds: IntSize) {
        if (interaction != null || pass != PointerEventPass.Final) return
        when (pointerEvent.type) {
            PointerEventType.Press -> {
                if (pointerEvent.changes.any { it.pressed && !it.isConsumed }) setPressed(true)
            }
            PointerEventType.Move -> {
                if (pressed) {
                    val canceled = pointerEvent.changes.any { change ->
                        change.isConsumed ||
                            change.position.x < 0f || change.position.y < 0f ||
                            change.position.x > bounds.width || change.position.y > bounds.height
                    }
                    if (canceled) setPressed(false)
                }
            }
            PointerEventType.Release, PointerEventType.Exit -> {
                if (pointerEvent.changes.none { it.pressed }) setPressed(false)
            }
        }
    }

    override fun onCancelPointerInput() {
        if (interaction == null) setPressed(false)
    }

    override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
        val placeable = measurable.measure(constraints)
        return layout(placeable.width, placeable.height) {
            if (!animActive) {
                placeable.place(0, 0)
            } else {
                placeable.placeWithLayer(0, 0) {
                    val s = scaleAnim?.value ?: 1f
                    scaleX = s
                    scaleY = s
                }
            }
        }
    }
}
