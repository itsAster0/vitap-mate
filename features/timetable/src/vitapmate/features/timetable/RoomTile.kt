package vitapmate.features.timetable

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import vitapmate.ui.nums

/** The room, large, in an expressive cookie shape (it's what you look for on the way), its block under it. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun RoomTile(room: String, block: String, fill: Color, onFill: Color, size: Dp, blockColor: Color = MaterialTheme.colorScheme.onSurfaceVariant, modifier: Modifier = Modifier) {
    Column(
        modifier.width(size + 4.dp).clearAndSetSemantics { contentDescription = "Room $room, $block" },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(size).background(fill, MaterialShapes.Cookie9Sided.toShape()).padding(14.dp), Alignment.Center) {
            Text(room.ifBlank { "–" }, Modifier.fitDown(), maxLines = 1, softWrap = false, style = MaterialTheme.typography.headlineSmallEmphasized.nums(), color = onFill)
        }
        if (block.isNotBlank()) {
            Spacer(Modifier.height(4.dp))
            Text(block, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, style = MaterialTheme.typography.labelMedium, color = blockColor)
        }
    }
}
