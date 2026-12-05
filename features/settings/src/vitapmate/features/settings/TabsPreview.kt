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
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import vitapmate.ui.AppTheme
import vitapmate.ui.Feature
import vitapmate.ui.FloatingNavBar
import vitapmate.ui.tappable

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
    val position = animateFloatAsState(active.toFloat(), spring(dampingRatio = 0.62f, stiffness = 520f), label = "tabs.preview.pill")
    FloatingNavBar(
        tabs = tabs,
        position = { position.value },
        modifier = modifier,
        itemModifier = { i, f ->
            Modifier
                .tappable({ onPick(i) }, f.label, Role.Tab)
                .semantics { selected = i == active }
                .testTag("settings.tabs.preview.${f.id}")
        },
    )
}
