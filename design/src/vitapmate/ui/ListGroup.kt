package vitapmate.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.SurfaceRole

internal val LocalInGroup = staticCompositionLocalOf { false }

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ListGroup(
    title: String?,
    modifier: Modifier = Modifier,
    footer: String? = null,
    titleEnd: String? = null,
    belowTitle: (@Composable () -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val shapes = AppTheme.shapes
    Column(modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
        title?.let {
            Row(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    it,
                    Modifier.weight(1f).semantics { heading() },
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.primary,
                )
                titleEnd?.let { end -> Text(end, style = MaterialTheme.typography.labelMedium.nums(), color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
        }
        belowTitle?.let { Box(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 10.dp)) { it() } }
        val design = AppTheme.design
        val expressive = design.surface.id == vitapmate.ui.system.EXPRESSIVE_ID
        val groupMod = if (expressive) Modifier.clip(shapes.extraLarge) else Modifier
        val gap = if (expressive) ListItemDefaults.SegmentedGap else 6.dp
        Column(groupMod, verticalArrangement = Arrangement.spacedBy(gap)) {
            CompositionLocalProvider(LocalInGroup provides true) { content() }
        }
        footer?.let {
            Text(
                it,
                Modifier.padding(start = 16.dp, top = 8.dp, end = 16.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
fun GroupSegment(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val design = AppTheme.design
    val shape = design.surface.containerShape(SurfaceRole.Panel, design.shapes.small)
    design.surface.Container(
        role = SurfaceRole.Panel,
        modifier = modifier.fillMaxWidth(),
        shape = shape,
        fill = AppTheme.colors.card,
        borderColor = null,
        onClick = null,
        padding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
    ) {
        Column(Modifier.fillMaxWidth(), content = content)
    }
}
