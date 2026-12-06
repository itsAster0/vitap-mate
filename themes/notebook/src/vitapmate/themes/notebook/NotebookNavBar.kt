package vitapmate.themes.notebook

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.*
import vitapmate.ui.Feature
import vitapmate.ui.FloatingNavBarHeight
import vitapmate.ui.FloatingNavBarPad
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.NavBarRenderer
import vitapmate.ui.system.SharedNavItem
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Floating index-card dock: cream card with an ink edge, a stitched inner seam, a sheet peeking out
 * below, and a highlighter swipe plus inked tab rule marking the active tab.
 */
object NotebookTabsNavBarRenderer : NavBarRenderer {
    override val id = NOTEBOOK_TABS_NAV_ID
    override val label = "Index Tabs"
    override val params = listOf(ParamInk, ParamHighlighter)

    @Composable
    override fun Draw(
        tabs: List<Feature>,
        position: () -> Float,
        modifier: Modifier,
        trackModifier: Modifier,
        lift: () -> Float,
        dragVelocity: () -> Float,
        filledIcon: (Feature) -> ImageVector,
        itemModifier: @Composable (index: Int, feature: Feature) -> Modifier,
    ) {
        if (tabs.isEmpty()) return
        val scheme = MaterialTheme.colorScheme
        val design = LocalDesign.current
        val dark = scheme.isDark()
        val ink = design.param(PARAM_INK, DEFAULT_INK)
        val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
        val shape = RoundedCornerShape(design.shapes.cornerRadius(16.dp))
        val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)
        val card = if (dark) scheme.surfaceContainerHigh else PaperWhite
        val edge = inkLine(scheme, dark, ink)
        val edgeWidth = inkWidth(design, 1.2f)
        val stitch = ruleColor(dark).copy(alpha = if (dark) 0.2f else 0.5f)
        val sheet = if (dark) Color.Black.copy(alpha = 0.45f) else lerp(PaperAged, InkNavy, 0.16f)
        val wash = highlighterColor(dark).copy(alpha = (if (dark) 0.22f else 0.36f) * (0.3f + 0.7f * highlight))
        val tabRule = scheme.primary
        val latestPosition by rememberUpdatedState(position)
        val latestLift by rememberUpdatedState(lift)
        val latestVelocity by rememberUpdatedState(dragVelocity)
        val elevation = (8f * design.config.shadowScale).coerceAtLeast(0f).dp
        val shadowTint = if (dark) Color.Black else InkNavy

        Box(
            modifier
                .padding(horizontal = 12.dp)
                .widthIn(max = maxWidth)
                .fillMaxWidth()
                .height(FloatingNavBarHeight)
                .drawWithCache {
                    val outline = shape.createOutline(size, layoutDirection, this)
                    val offset = 3.dp.toPx()
                    onDrawBehind { translate(offset * 0.6f, offset) { drawOutline(outline, sheet) } }
                }
                .shadow(elevation, shape, clip = false, ambientColor = shadowTint, spotColor = shadowTint)
                .clip(shape)
                .background(card, shape)
                .then(if (edgeWidth > 0.dp) Modifier.border(edgeWidth, edge, shape) else Modifier)
                .then(trackModifier),
        ) {
            Box(
                Modifier
                    .fillMaxSize()
                    .drawBehind {
                        val count = tabs.size
                        val seam = 4.dp.toPx()
                        val corner = (16.dp.toPx() * design.config.cornerScale - seam).coerceAtLeast(0f)
                        drawRoundRect(
                            color = stitch,
                            topLeft = Offset(seam, seam),
                            size = Size(size.width - seam * 2f, size.height - seam * 2f),
                            cornerRadius = CornerRadius(corner, corner),
                            style = Stroke(
                                width = 0.9.dp.toPx(),
                                pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx())),
                            ),
                        )

                        val pad = FloatingNavBarPad.toPx()
                        val trackW = (size.width - pad * 2f).coerceAtLeast(1f)
                        val slotW = trackW / count
                        val pos = latestPosition().coerceIn(0f, (count - 1).toFloat())
                        val liftNow = latestLift()
                        val frac = abs(pos - pos.roundToInt()) * 2f
                        val stretch = maxOf(frac * 0.14f, (abs(latestVelocity()) * 2.6f).coerceIn(0f, 1f) * 0.16f)
                        val markW = (slotW * (0.84f + stretch)).coerceAtMost(trackW)
                        val centerX = pad + (pos + 0.5f) * slotW
                        val left = (centerX - markW / 2f).coerceIn(pad, (size.width - pad - markW).coerceAtLeast(pad))
                        val top = pad + 2.dp.toPx() - liftNow * 1.5.dp.toPx()
                        val markH = size.height - top - pad - 2.dp.toPx()
                        val r = 10.dp.toPx() * design.config.cornerScale

                        // Marker swipe behind the active tab, slanted like a hand-drawn highlight.
                        rotate(-2.5f, pivot = Offset(centerX, size.height / 2f)) {
                            drawRoundRect(
                                color = wash,
                                topLeft = Offset(left, top),
                                size = Size(markW, markH),
                                cornerRadius = CornerRadius(r, r),
                            )
                        }
                        // Inked tab rule above the active icon, like the tab of an index divider.
                        val ruleW = markW * 0.36f
                        drawLine(
                            color = tabRule,
                            start = Offset(centerX - ruleW / 2f, seam + 1.2.dp.toPx()),
                            end = Offset(centerX + ruleW / 2f, seam + 1.2.dp.toPx()),
                            strokeWidth = (2f + liftNow).dp.toPx(),
                            cap = StrokeCap.Round,
                        )
                    },
            )
            Row(Modifier.fillMaxSize().padding(FloatingNavBarPad), verticalAlignment = Alignment.CenterVertically) {
                tabs.forEachIndexed { index, feature ->
                    SharedNavItem(
                        feature = feature,
                        index = index,
                        position = position,
                        activeTint = scheme.primary,
                        inactiveTint = scheme.onSurfaceVariant,
                        filledIcon = filledIcon,
                        modifier = Modifier.weight(1f).fillMaxHeight().then(itemModifier(index, feature)),
                    )
                }
            }
        }
    }
}
