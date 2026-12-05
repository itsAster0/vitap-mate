package vitapmate.ui

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import kotlin.math.roundToInt

val FloatingNavBarHeight = 62.dp
val FloatingNavBarPad = 5.dp

/** Floating pill navigation bar shared by the live shell bar and the settings tab-order preview. */
@Composable
fun FloatingNavBar(
    tabs: List<Feature>,
    position: () -> Float,
    modifier: Modifier = Modifier,
    trackModifier: Modifier = Modifier,
    lift: () -> Float = { 0f },
    dragVelocity: () -> Float = { 0f },
    filledIcon: (Feature) -> ImageVector = { it.icon },
    itemModifier: @Composable (index: Int, feature: Feature) -> Modifier,
) {
    if (tabs.isEmpty()) return
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    val maxWidth = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)

    val barBg = scheme.surfaceContainerHigh.copy(alpha = if (dark) 0.96f else 0.97f)
    val barRim = scheme.outlineVariant.copy(alpha = if (dark) 0.55f else 0.65f)
    val restPillFill = if (dark) scheme.onSurface.copy(alpha = 0.13f) else scheme.primaryContainer.copy(alpha = 0.72f)
    val restPillRim = if (dark) scheme.onSurface.copy(alpha = 0.10f) else scheme.primary.copy(alpha = 0.16f)
    val glassRim = if (dark) scheme.onSurface.copy(alpha = 0.42f) else scheme.primary.copy(alpha = 0.52f)
    val activeTint = if (dark) scheme.onSurface else scheme.onPrimaryContainer
    val inactiveTint = scheme.onSurfaceVariant
    val sheenColor = scheme.onSurface

    val latestPosition by rememberUpdatedState(position)
    val latestLift by rememberUpdatedState(lift)
    val latestVelocity by rememberUpdatedState(dragVelocity)

    Surface(
        modifier = modifier
            .padding(horizontal = 12.dp)
            .widthIn(max = maxWidth)
            .fillMaxWidth()
            .height(FloatingNavBarHeight),
        shape = CircleShape,
        color = barBg,
        shadowElevation = 10.dp,
        tonalElevation = 2.dp,
    ) {
        Box(
            Modifier
                .fillMaxSize()
                .border(1.dp, barRim, CircleShape)
                .then(trackModifier),
        ) {
            Box(
                Modifier
                    .fillMaxSize()
                    .drawBehind {
                        val count = tabs.size
                        if (count <= 0) return@drawBehind
                        val pad = FloatingNavBarPad.toPx()
                        val trackW = (size.width - pad * 2f).coerceAtLeast(1f)
                        val trackH = (size.height - pad * 2f).coerceAtLeast(1f)
                        val pos = latestPosition().coerceIn(0f, (count - 1).toFloat())
                        val slotW = trackW / count

                        val liftNow = latestLift()
                        val frac = abs(pos - pos.roundToInt()) * 2f
                        val speedStretch = (abs(latestVelocity()) * 2.8f).coerceIn(0f, 1f)
                        val stretch = maxOf(frac * 0.15f, speedStretch * 0.18f) + liftNow * 0.06f

                        val pillW = (slotW * (1f + stretch)).coerceAtMost(trackW)
                        val extraH = pad * 1.1f * liftNow
                        val pillH = trackH + extraH
                        val centerX = pad + (pos + 0.5f) * slotW
                        val minLeft = pad - (pad * 0.5f * liftNow)
                        val maxLeft = (size.width - minLeft - pillW).coerceAtLeast(minLeft)
                        val left = (centerX - pillW * 0.5f).coerceIn(minLeft, maxLeft)
                        val top = (size.height - pillH) * 0.5f
                        val radius = CornerRadius(pillH * 0.5f, pillH * 0.5f)

                        val activeMotion = maxOf(liftNow, frac * 0.7f)
                        val fillAlpha = restPillFill.alpha * (1f - liftNow * 0.35f)
                        drawRoundRect(
                            color = restPillFill.copy(alpha = fillAlpha),
                            topLeft = Offset(left, top),
                            size = Size(pillW, pillH),
                            cornerRadius = radius,
                        )

                        val sheenAlpha = (liftNow * 0.12f + frac * 0.06f).coerceIn(0f, 0.16f)
                        if (sheenAlpha > 0.004f) {
                            drawRoundRect(
                                brush = Brush.verticalGradient(
                                    colors = listOf(sheenColor.copy(alpha = sheenAlpha), Color.Transparent),
                                    startY = top,
                                    endY = top + pillH * 0.75f,
                                ),
                                topLeft = Offset(left, top),
                                size = Size(pillW, pillH),
                                cornerRadius = radius,
                            )
                        }

                        val rimColor = lerp(restPillRim, glassRim, activeMotion)
                        drawRoundRect(
                            color = rimColor,
                            topLeft = Offset(left, top),
                            size = Size(pillW, pillH),
                            cornerRadius = radius,
                            style = Stroke(width = (1.dp + (activeMotion * 0.35f).dp).toPx()),
                        )
                    },
            )

            Row(
                Modifier.fillMaxSize().padding(FloatingNavBarPad),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                tabs.forEachIndexed { index, feature ->
                    FloatingNavItem(
                        feature = feature,
                        index = index,
                        position = position,
                        activeTint = activeTint,
                        inactiveTint = inactiveTint,
                        filledIcon = filledIcon,
                        modifier = Modifier.weight(1f).fillMaxHeight().then(itemModifier(index, feature)),
                    )
                }
            }
        }
    }
}

@Composable
private fun FloatingNavItem(
    feature: Feature,
    index: Int,
    position: () -> Float,
    activeTint: Color,
    inactiveTint: Color,
    filledIcon: (Feature) -> ImageVector,
    modifier: Modifier = Modifier,
) {
    val filled = remember(feature.id, feature.icon) { filledIcon(feature) }
    val latestPosition by rememberUpdatedState(position)
    val emphasized by remember(index) { derivedStateOf { abs(latestPosition() - index) < 0.5f } }
    val labelStyle = MaterialTheme.typography.labelSmall.copy(
        fontSize = 10.5.sp,
        lineHeight = 12.sp,
        letterSpacing = 0.sp,
        fontWeight = if (emphasized) FontWeight.SemiBold else FontWeight.Medium,
    )

    Column(
        modifier.padding(horizontal = 2.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Box(
            Modifier
                .size(21.dp)
                .graphicsLayer {
                    val p = (1f - abs(latestPosition() - index)).coerceIn(0f, 1f)
                    val s = 1f + 0.07f * p
                    scaleX = s
                    scaleY = s
                },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                feature.icon,
                contentDescription = null,
                modifier = Modifier.fillMaxSize().graphicsLayer {
                    alpha = 1f - (1f - abs(latestPosition() - index)).coerceIn(0f, 1f)
                },
                tint = inactiveTint,
            )
            Icon(
                filled,
                contentDescription = null,
                modifier = Modifier.fillMaxSize().graphicsLayer {
                    alpha = (1f - abs(latestPosition() - index)).coerceIn(0f, 1f)
                },
                tint = activeTint,
            )
        }
        BasicText(
            feature.label,
            style = labelStyle,
            color = { lerp(inactiveTint, activeTint, (1f - abs(latestPosition() - index)).coerceIn(0f, 1f)) },
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
