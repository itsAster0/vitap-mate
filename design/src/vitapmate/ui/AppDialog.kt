package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.BasicAlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.SurfaceRole

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
fun AppDialog(
    onDismiss: () -> Unit,
    title: String,
    confirm: String,
    onConfirm: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    danger: Boolean = false,
    confirmEnabled: Boolean = true,
    confirmTag: String = "dialog.confirm",
    dismiss: String = "Cancel",
    dismissTag: String = "dialog.dismiss",
    onDismissButton: () -> Unit = onDismiss,
    extra: (@Composable () -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit = {},
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val design = AppTheme.design
    BasicAlertDialog(onDismiss, modifier.semantics { testTagsAsResourceId = true }) {
        design.surface.Container(
            role = SurfaceRole.Dialog,
            modifier = Modifier.widthIn(max = 400.dp),
            shape = design.surface.containerShape(SurfaceRole.Dialog, design.shapes.dialog),
            fill = scheme.surfaceContainerHigh,
            borderColor = null,
            onClick = null,
            padding = PaddingValues(start = 20.dp, top = 24.dp, end = 20.dp, bottom = 20.dp),
        ) {
            Column {
                if (icon != null) ThemeBadge(
                    role = BadgeRole.Hero,
                    fill = if (danger) tones.danger.subtle else tones.accent,
                    modifier = Modifier.align(Alignment.CenterHorizontally).padding(bottom = 16.dp).size(60.dp),
                    variant = if (danger) 0 else 1,
                ) { Icon(icon, null, Modifier.size(26.dp), tint = if (danger) tones.danger.base else tones.onAccent) }
                Text(
                    title,
                    Modifier.fillMaxWidth().semantics { heading() },
                    style = MaterialTheme.typography.headlineSmall,
                    color = scheme.onSurface,
                    textAlign = if (icon != null) TextAlign.Center else TextAlign.Start,
                )
                CompositionLocalProvider(LocalTextStyle provides MaterialTheme.typography.bodyMedium, LocalContentColor provides scheme.onSurfaceVariant) {
                    Column(Modifier.weight(1f, fill = false).padding(top = 12.dp).verticalScroll(rememberScrollState()), content = content)
                }
                extra?.let { Box(Modifier.align(Alignment.CenterHorizontally).padding(top = 8.dp)) { it() } }
                Row(Modifier.padding(top = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    val side = Modifier.weight(1f).heightIn(min = 48.dp)
                    Button(
                        onPress = onDismissButton,
                        modifier = side.testTag(dismissTag),
                        variant = ButtonVariant.Tonal,
                    ) { Text(dismiss, maxLines = 1) }
                    Button(
                        onPress = if (confirmEnabled) onConfirm else null,
                        modifier = side.testTag(confirmTag),
                        variant = if (danger) ButtonVariant.Danger else ButtonVariant.Primary,
                    ) { Text(confirm, maxLines = 1) }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun DialogRows(rows: List<Pair<String, String>>, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val shapes = AppTheme.shapes
    Column(modifier.clip(shapes.largeIncreased), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
        rows.forEach { (label, value) ->
            Row(
                Modifier.fillMaxWidth().background(scheme.surfaceContainerHighest, shapes.extraSmall).padding(horizontal = 14.dp, vertical = 11.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (label.isNotBlank()) Text(label, Modifier.width(72.dp), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
                Text(value, style = MaterialTheme.typography.titleSmall, color = scheme.onSurface)
            }
        }
    }
}
