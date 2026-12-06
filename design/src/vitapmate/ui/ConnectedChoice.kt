package vitapmate.ui

import androidx.compose.runtime.*
import androidx.compose.foundation.layout.*
import androidx.compose.animation.*
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.boundsInParent
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.IntOffset
import kotlin.math.roundToInt
import vitapmate.ui.system.EXPRESSIVE_ID

private val TightPadding = 6.dp

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun <T> ConnectedChoice(
    options: List<T>,
    selected: T,
    onSelect: (T) -> Unit,
    tag: String,
    key: (T) -> String,
    label: (T) -> String,
    modifier: Modifier = Modifier,
    icon: ((T) -> ImageVector)? = null,
    iconOnly: Boolean = false,
    labelOnSelected: Boolean = false,
    badge: ((T) -> Int)? = null,
    position: (() -> Float)? = null,
) {
    val style = MaterialTheme.typography.labelLarge
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val direction = LocalLayoutDirection.current
    val gap = ButtonGroupDefaults.ConnectedSpaceBetween
    BoxWithConstraints(if (iconOnly) modifier else modifier.fillMaxWidth()) {
        val texts = if (iconOnly) options.map { 0.dp } else options.map { with(density) { (measurer.measure(label(it), style, maxLines = 1, softWrap = false).size.width + 1).toDp() } }
        val slot = (maxWidth - gap * (options.size - 1)) / options.size
        val iconSpace = ToggleButtonDefaults.IconSize + ToggleButtonDefaults.IconSpacing
        val roomy = ButtonDefaults.SmallContentPadding
        val sides = roomy.calculateLeftPadding(direction) + roomy.calculateRightPadding(direction)
        val icons = icon != null && texts.all { it + sides + iconSpace <= slot }
        val fits = iconOnly || texts.all { it + sides + (if (icons) iconSpace else 0.dp) <= slot }
        val even = fits || texts.all { it + TightPadding * 2 <= slot }
        val haptics = rememberHaptics()
        val tones = AppTheme.tones
        val count = @Composable { option: T ->
            badge?.invoke(option)?.takeIf { it > 0 }?.let {
                Text(
                    "$it",
                    Modifier.padding(start = ToggleButtonDefaults.IconSpacing).background(tones.accent, CircleShape).widthIn(min = 18.dp).padding(horizontal = 5.dp),
                    style = MaterialTheme.typography.labelSmallEmphasized.nums(),
                    color = tones.onAccent,
                    textAlign = TextAlign.Center,
                    maxLines = 1,
                )
            }
        }
        // Labels on every button whenever they fit; icon-only buttons are hard to tell apart.
        val growing = labelOnSelected && icon != null && !even
        val colors = ToggleButtonDefaults.colors()
        val clear = ToggleButtonDefaults.colors(containerColor = Color.Transparent, checkedContainerColor = Color.Transparent)
        val shapes = options.indices.map { i ->
            when (i) {
                0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                options.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
            }
        }
        val pill = rememberPillEdges(position ?: { options.indexOf(selected).toFloat() })
        val bounds = remember(options.size) { List(options.size) { Rect.Zero }.toMutableStateList() }
        val design = AppTheme.design
        val cornerScale = design.config.cornerScale
        val isExpressive = design.controls.id == EXPRESSIVE_ID
        fun atBound(x: Float, side: (Rect) -> Float): Float {
            if (bounds.isEmpty()) return 0f
            if (bounds.size == 1) return side(bounds[0])
            val c = x.coerceIn(0f, bounds.lastIndex.toFloat())
            val i = c.toInt().coerceAtMost(bounds.lastIndex - 1)
            return side(bounds[i]) + (side(bounds[i + 1]) - side(bounds[i])) * (c - i)
        }
        val rowContent: @Composable () -> Unit = {
            Row(
                (if (iconOnly) Modifier else Modifier.fillMaxWidth()).then(
                    if (!isExpressive) Modifier else Modifier.drawBehind {
                        if (bounds.any { it.width <= 0f }) return@drawBehind
                        // shortcut: the visible button is ToggleButtonDefaults.MinHeight inside its 48dp touch target; a label taller than that at a large font scale draws a slightly short pill.
                        val h = minOf(bounds[0].height, ToggleButtonDefaults.MinHeight.toPx())
                        val top = bounds[0].center.y - h / 2
                        bounds.forEachIndexed { i, b ->
                            val outline = shapes[i].shape.createOutline(Size(b.width, h), layoutDirection, this)
                            translate(b.left, top) { drawOutline(outline, colors.containerColor, alpha = 1f - pill.covered(i)) }
                        }
                        val l = atBound(pill.left.value) { it.left }
                        val r = atBound(pill.right.value - 1f) { it.right }
                        if (r > l) {
                            val cr = (h / 2f) * cornerScale.coerceIn(0f, 1f)
                            drawRoundRect(colors.checkedContainerColor, Offset(l, top), Size(r - l, h), CornerRadius(cr, cr))
                        }
                    },
                ),
                horizontalArrangement = Arrangement.spacedBy(if (isExpressive) gap else 2.dp),
            ) {
                options.forEachIndexed { i, option ->
                    val on = option == selected
                    val weight by animateFloatAsState(if (growing && on) 2.6f else 1f, MaterialTheme.motionScheme.fastSpatialSpec(), label = "choice.weight")
                    ToggleButton(
                        checked = on,
                        onCheckedChange = { haptics.tick(); onSelect(option) },
                        modifier = when {
                            growing -> Modifier.weight(weight)
                            iconOnly -> Modifier.size(width = 56.dp, height = 40.dp)
                            even -> Modifier.weight(1f)
                            else -> Modifier.weight((texts[i] + TightPadding * 2).value)
                        }
                            .onPlaced { bounds[i] = it.boundsInParent() }
                            .semantics { role = Role.RadioButton }
                            .testTag("$tag.${key(option)}"),
                        shapes = shapes[i],
                        colors = clear,
                        contentPadding = if (fits && !growing) roomy else PaddingValues(horizontal = TightPadding),
                    ) {
                        CompositionLocalProvider(LocalContentColor provides lerp(colors.contentColor, colors.checkedContentColor, pill.covered(i))) {
                            when {
                                iconOnly && icon != null -> Icon(icon(option), label(option), Modifier.size(ToggleButtonDefaults.IconSize))
                                growing -> {
                                    Icon(icon(option), if (on) null else label(option), Modifier.size(ToggleButtonDefaults.IconSize))
                                    AnimatedVisibility(on, enter = expandHorizontally() + fadeIn(), exit = shrinkHorizontally() + fadeOut()) {
                                        Text(label(option), Modifier.padding(start = ToggleButtonDefaults.IconSpacing), maxLines = 1, softWrap = false, style = style)
                                    }
                                    count(option)
                                }
                                else -> {
                                    if (icons) {
                                        Icon(icon(option), null, Modifier.size(ToggleButtonDefaults.IconSize))
                                        Spacer(Modifier.size(ToggleButtonDefaults.IconSpacing))
                                    }
                                    Text(label(option), maxLines = 1, softWrap = false, overflow = TextOverflow.Visible, style = style)
                                    count(option)
                                }
                            }
                        }
                    }
                }
            }
        }
        if (isExpressive) {
            rowContent()
        } else {
            design.controls.SegmentedChrome(if (iconOnly) Modifier else Modifier.fillMaxWidth()) {
                val ready = bounds.all { it.width > 0f }
                if (ready) {
                    val hPx = minOf(bounds[0].height, with(density) { ToggleButtonDefaults.MinHeight.toPx() })
                    val topPx = bounds[0].center.y - hPx / 2f
                    val lPx = atBound(pill.left.value) { it.left }
                    val rPx = atBound(pill.right.value - 1f) { it.right }
                    val wPx = (rPx - lPx).coerceAtLeast(1f)
                    design.controls.SegmentedPill(
                        modifier = Modifier
                            .align(Alignment.TopStart)
                            .offset { IntOffset(lPx.roundToInt(), topPx.roundToInt()) }
                            .size(with(density) { wPx.toDp() }, with(density) { hPx.toDp() }),
                        fill = colors.checkedContainerColor,
                    )
                }
                rowContent()
            }
        }
    }
}
