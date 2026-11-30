package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/** Nothing to show (e.g. nothing posted yet): icon in an expressive shape, title, message, optional action. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun EmptyView(
    icon: ImageVector,
    title: String,
    modifier: Modifier = Modifier,
    message: String? = null,
    action: (@Composable () -> Unit)? = null,
) {
    val scheme = MaterialTheme.colorScheme
    Column(
        modifier.padding(horizontal = Space.xl, vertical = 48.dp).widthIn(max = 420.dp).testTag("empty"),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(80.dp).background(scheme.surfaceContainerHighest, MaterialShapes.Cookie12Sided.toShape()), Alignment.Center) {
            Icon(icon, null, Modifier.size(32.dp), tint = scheme.onSurfaceVariant)
        }
        Spacer(Modifier.height(Space.xl))
        Text(title, style = MaterialTheme.typography.titleLargeEmphasized, textAlign = TextAlign.Center)
        message?.let {
            Spacer(Modifier.height(Space.xs))
            Text(it, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
        action?.let {
            Spacer(Modifier.height(Space.lg))
            it()
        }
    }
}
