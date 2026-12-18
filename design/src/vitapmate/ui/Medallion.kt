package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun Medallion(value: String, caption: String, fill: Color, onFill: Color, size: Dp, blockColor: Color = MaterialTheme.colorScheme.onSurfaceVariant, modifier: Modifier = Modifier, label: String? = null) {
    Column(
        modifier.width(size + 4.dp).clearAndSetSemantics { contentDescription = label ?: "$value, $caption" },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(size).background(fill, MaterialShapes.Cookie9Sided.toShape()).padding(14.dp), Alignment.Center) {
            Text(value.ifBlank { "–" }, Modifier.fitDown(), maxLines = 1, softWrap = false, style = MaterialTheme.typography.headlineSmallEmphasized.nums(), color = onFill)
        }
        if (caption.isNotBlank()) {
            Spacer(Modifier.height(4.dp))
            Text(caption, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, style = MaterialTheme.typography.labelMedium, color = blockColor)
        }
    }
}
