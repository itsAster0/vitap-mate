package vitapmate.features.settings

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import kotlin.math.abs
import kotlin.math.roundToInt
import vitapmate.ui.AppTheme
import vitapmate.ui.Feature
import vitapmate.ui.tappable

// Mirrors app/src/vitapmate/NavBar.kt so the preview reads as the real bar.
private val BarHeight = 62.dp
private val BarPad = 5.dp

/** A phone's bottom edge: a mock page under the floating bar, which moves its pill when tapped. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun BarStage(tabs: List<Feature>, active: Int, onPick: (Int) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val fade = MaterialTheme.motionScheme.fastEffectsSpec<Float>()
    val frame = RoundedCornerShape(22.dp)
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)
            .background(AppTheme.colors.card, MaterialTheme.shapes.extraLarge).padding(12.dp)
            .testTag("settings.tabs.preview"),
    ) {
        Row(Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = 2.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Live preview", Modifier.weight(1f), style = MaterialTheme.typography.titleSmall, color = scheme.onSurface)
            Text("Tap the bar to try it", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        }
        Box(Modifier.fillMaxWidth().height(184.dp).clip(frame).background(scheme.background).border(1.dp, scheme.outlineVariant, frame)) {
            Column(Modifier.padding(start = 14.dp, end = 14.dp, top = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                AnimatedContent(
                    tabs.getOrNull(active)?.label.orEmpty(),
                    transitionSpec = { fadeIn(fade) togetherWith fadeOut(fade) },
                    label = "tabs.preview.title",
                ) { Text(it, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, color = scheme.onSurface, maxLines = 1) }
                listOf(0.7f, 0.52f, 0.84f).forEach { SkeletonRow(it) }
            }
            Box(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(96.dp)
                    .background(Brush.verticalGradient(0f to Color.Transparent, 0.7f to scheme.background)),
            )
            PreviewBar(tabs, active, onPick, Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp))
            Box(
                Modifier.align(Alignment.BottomCenter).padding(bottom = 5.dp).size(64.dp, 3.dp)
                    .background(scheme.onSurface.copy(alpha = 0.4f), CircleShape),
            )
        }
    }
}

@Composable
private fun SkeletonRow(width: Float) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().height(44.dp).background(scheme.surfaceContainer, RoundedCornerShape(14.dp)).padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(24.dp).background(scheme.surfaceContainerHighest, CircleShape))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Box(Modifier.fillMaxWidth(width).height(8.dp).background(scheme.surfaceContainerHighest, CircleShape))
            Box(Modifier.fillMaxWidth(width - 0.3f).height(8.dp).background(scheme.surfaceContainerHighest.copy(alpha = 0.6f), CircleShape))
        }
    }
}

@Composable
private fun PreviewBar(tabs: List<Feature>, active: Int, onPick: (Int) -> Unit, modifier: Modifier = Modifier) {
    if (tabs.isEmpty()) return
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    val position = animateFloatAsState(active.toFloat(), spring(dampingRatio = 0.62f, stiffness = 520f), label = "tabs.preview.pill")
    val barBg = scheme.surfaceContainerHigh.copy(alpha = if (dark) 0.96f else 0.97f)
    val barRim = scheme.outlineVariant.copy(alpha = if (dark) 0.55f else 0.65f)
    val pillFill = if (dark) scheme.onSurface.copy(alpha = 0.13f) else scheme.primaryContainer.copy(alpha = 0.72f)
    val pillRim = if (dark) scheme.onSurface.copy(alpha = 0.10f) else scheme.primary.copy(alpha = 0.16f)
    val glassRim = if (dark) scheme.onSurface.copy(alpha = 0.42f) else scheme.primary.copy(alpha = 0.52f)
    val activeTint = if (dark) scheme.onSurface else scheme.onPrimaryContainer
    val inactiveTint = scheme.onSurfaceVariant
    Surface(
        modifier.padding(horizontal = 12.dp).widthIn(max = (tabs.size * 94).dp.coerceIn(216.dp, 388.dp)).fillMaxWidth().height(BarHeight),
        shape = CircleShape,
        color = barBg,
        shadowElevation = 10.dp,
        tonalElevation = 2.dp,
    ) {
        Box(
            Modifier.fillMaxSize().border(1.dp, barRim, CircleShape).drawBehind {
                val count = tabs.size
                val pad = BarPad.toPx()
                val trackW = (size.width - pad * 2f).coerceAtLeast(1f)
                val slotW = trackW / count
                val pos = position.value.coerceIn(0f, (count - 1).toFloat())
                // The pill stretches mid-flight, as the real bar's does while it glides.
                val frac = abs(pos - pos.roundToInt()) * 2f
                val pillW = (slotW * (1f + frac * 0.15f)).coerceAtMost(trackW)
                val pillH = size.height - pad * 2f
                val left = (pad + (pos + 0.5f) * slotW - pillW / 2f).coerceIn(pad, size.width - pad - pillW)
                val radius = CornerRadius(pillH / 2f)
                drawRoundRect(pillFill, Offset(left, pad), Size(pillW, pillH), radius)
                drawRoundRect(lerp(pillRim, glassRim, frac * 0.7f), Offset(left, pad), Size(pillW, pillH), radius, Stroke(1.dp.toPx()))
            },
        ) {
            Row(Modifier.fillMaxSize().padding(BarPad), verticalAlignment = Alignment.CenterVertically) {
                tabs.forEachIndexed { i, f ->
                    PreviewItem(f, i, i == active, { position.value }, activeTint, inactiveTint, { onPick(i) }, Modifier.weight(1f).fillMaxHeight())
                }
            }
        }
    }
}

@Composable
private fun PreviewItem(
    feature: Feature,
    index: Int,
    selected: Boolean,
    position: () -> Float,
    activeTint: Color,
    inactiveTint: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    fun lit() = (1f - abs(position() - index)).coerceIn(0f, 1f)
    val style = MaterialTheme.typography.labelSmall.copy(
        fontSize = 10.5.sp,
        lineHeight = 12.sp,
        letterSpacing = 0.sp,
        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
    )
    Column(
        modifier.tappable(onClick, feature.label, Role.Tab).semantics { this.selected = selected }
            .testTag("settings.tabs.preview.${feature.id}").padding(horizontal = 2.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Box(
            Modifier.size(21.dp).graphicsLayer {
                val s = 1f + 0.07f * lit()
                scaleX = s
                scaleY = s
            },
        ) {
            Icon(feature.icon, null, Modifier.fillMaxSize().graphicsLayer { alpha = 1f - lit() }, tint = inactiveTint)
            Icon(feature.icon, null, Modifier.fillMaxSize().graphicsLayer { alpha = lit() }, tint = activeTint)
        }
        BasicText(
            feature.label,
            style = style,
            color = { lerp(inactiveTint, activeTint, lit()) },
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
