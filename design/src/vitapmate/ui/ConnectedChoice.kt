package vitapmate.ui

import androidx.compose.runtime.*
import androidx.compose.foundation.layout.*
import androidx.compose.animation.*
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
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

/** Side padding of the buttons when a label would not fit the default padding. */
private val TightPadding = 6.dp

/**
 * One of [options], as M3 Expressive connected toggle buttons sharing the width; the selected one
 * fills with the primary colour and rounds fully. Each button is tagged `<tag>.<key>`. With
 * [iconOnly] the buttons show just the icon (the label is read out) and take only their size.
 * With [labelOnSelected], when the labels don't fit side by side, every button shows its icon and
 * only the selected one adds its label, growing with a spring while the others shrink. Labels never truncate: when space is short the
 * icons drop, then the padding tightens, then the buttons take widths by their labels. [badge]
 * puts a count (when above 0) in a small accent pill after a button's content. The selection is one
 * pill that slides and stretches between buttons; with a pager, pass its live [position] (page plus
 * offset) so the pill follows a swipe.
 */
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
        // The buttons draw no container: the row draws each one's track and one primary pill that
        // slides between them (riding [position] when a pager drives it), like the timetable's week strip.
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
        Row(
            (if (iconOnly) Modifier else Modifier.fillMaxWidth()).drawBehind {
                if (bounds.any { it.width <= 0f }) return@drawBehind
                // shortcut: the visible button is ToggleButtonDefaults.MinHeight inside its 48dp touch target; a label taller than that at a large font scale draws a slightly short pill.
                val h = minOf(bounds[0].height, ToggleButtonDefaults.MinHeight.toPx())
                val top = bounds[0].center.y - h / 2
                bounds.forEachIndexed { i, b ->
                    val outline = shapes[i].shape.createOutline(Size(b.width, h), layoutDirection, this)
                    translate(b.left, top) { drawOutline(outline, colors.containerColor, alpha = 1f - pill.covered(i)) }
                }
                // An edge between slots lies between those buttons' edges.
                fun at(x: Float, side: (Rect) -> Float): Float {
                    if (bounds.size == 1) return side(bounds[0])
                    val c = x.coerceIn(0f, bounds.lastIndex.toFloat())
                    val i = c.toInt().coerceAtMost(bounds.lastIndex - 1)
                    return side(bounds[i]) + (side(bounds[i + 1]) - side(bounds[i])) * (c - i)
                }
                val l = at(pill.left.value) { it.left }
                val r = at(pill.right.value - 1f) { it.right }
                if (r > l) drawRoundRect(colors.checkedContainerColor, Offset(l, top), Size(r - l, h), CornerRadius(h / 2))
            },
            horizontalArrangement = Arrangement.spacedBy(gap),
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
}
