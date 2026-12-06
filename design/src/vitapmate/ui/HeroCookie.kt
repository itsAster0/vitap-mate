package vitapmate.ui

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import vitapmate.ui.system.BadgeRole

/**
 * Theme-aware decorative watermark behind an accent-fill header (Profile's hero, Settings' header,
 * More's changes banner). Uses the active theme's [BadgeRole.Watermark] silhouette so Retro Pixel
 * renders a stepped pixel watermark, Christmas a festive star, Liquid Glass a luminous orb, and
 * Material 3 the classic 9-sided cookie.
 */
@Composable
fun Modifier.heroCookie(): Modifier {
    val color = AppTheme.tones.accent.copy(alpha = 0.1f)
    val shape = AppTheme.design.surface.badgeShape(BadgeRole.Watermark)
    return drawWithCache {
        val side = 220.dp.toPx()
        val outline = shape.createOutline(Size(side, side), layoutDirection, this)
        val left = if (layoutDirection == LayoutDirection.Ltr) size.width - side + 70.dp.toPx() else -70.dp.toPx()
        onDrawBehind { translate(left, -80.dp.toPx()) { drawOutline(outline, color) } }
    }
}

/** Semantic theme-fitted badge/emblem container delegating silhouette and chrome to [AppTheme.design]. */
@Composable
fun ThemeBadge(
    role: BadgeRole,
    fill: Color,
    modifier: Modifier = Modifier,
    variant: Int = 0,
    borderColor: Color? = null,
    content: @Composable BoxScope.() -> Unit,
) = AppTheme.design.surface.Badge(role, fill, modifier, variant, borderColor, content)
