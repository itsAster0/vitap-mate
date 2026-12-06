package vitapmate.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import vitapmate.ui.system.BadgeRole

@Composable
fun Avatar(
    letters: String,
    size: Dp,
    modifier: Modifier = Modifier,
    shape: Shape? = null,
    style: TextStyle = MaterialTheme.typography.titleSmall,
) {
    val photo by rememberAvatarBitmap()
    val scheme = MaterialTheme.colorScheme
    val resolvedShape = shape ?: AppTheme.design.surface.badgeShape(BadgeRole.Avatar)
    ThemeBadge(
        role = BadgeRole.Avatar,
        fill = scheme.primaryContainer,
        modifier = modifier.size(size).testTag(if (photo != null) "avatar.photo" else "avatar.initial"),
    ) {
        val image = photo
        if (image != null) Image(image, null, Modifier.size(size).clip(resolvedShape), contentScale = ContentScale.Crop)
        else Text(letters.ifBlank { "•" }, style = style, color = scheme.onPrimaryContainer)
    }
}
