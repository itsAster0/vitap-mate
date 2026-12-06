package vitapmate.themes.notebook

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.*
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.LocalDesign
import vitapmate.ui.system.SurfaceRole

/**
 * Paper container: warm sheet, faint blue ruling and a crimson margin on cards and panels, a crisp
 * fountain-pen edge, a dog-ear fold on cards/dialogs/primary tiles, and a sheet peeking out beneath.
 */
@Composable
internal fun PaperContainerImpl(
    role: SurfaceRole,
    modifier: Modifier,
    shape: Shape,
    fill: Color,
    borderColor: Color?,
    onClick: (() -> Unit)?,
    padding: PaddingValues,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val lines = design.param(PARAM_LINES, DEFAULT_LINES)
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val warmth = design.param(PARAM_WARMTH, DEFAULT_WARMTH)
    val isPrimary = role == SurfaceRole.TilePrimary

    val warmTint = if (dark) Color(0xFF26302A) else Color(0xFFFFF3DC)
    val warmFactor = when (role) {
        SurfaceRole.TilePrimary -> 0f
        SurfaceRole.TopBar, SurfaceRole.Input -> 0.12f
        SurfaceRole.Chip -> 0.2f
        else -> if (dark) 0.22f else 0.38f
    }
    val paper = lerp(fill, warmTint, warmth * warmFactor)

    val ruled = (role == SurfaceRole.Card || role == SurfaceRole.Panel) && lines > 0.02f
    val earDp = (shape as? NotebookPaperShape)?.dogEar ?: 0.dp
    val stacked = design.config.shadowScale > 0.02f && when (role) {
        SurfaceRole.Card, SurfaceRole.Tile, SurfaceRole.TilePrimary, SurfaceRole.Dialog -> true
        else -> false
    }

    val edge = borderColor ?: if (isPrimary) {
        lerp(fill, if (dark) Color.White else Color.Black, 0.32f)
    } else {
        inkLine(scheme, dark, ink).copy(alpha = if (role == SurfaceRole.Panel) 0.62f else 0.85f)
    }
    val edgeWidth = inkWidth(
        design,
        when (role) {
            SurfaceRole.Card, SurfaceRole.Dialog, SurfaceRole.Toast -> 1.1f
            SurfaceRole.Tile, SurfaceRole.TilePrimary -> 1.0f
            SurfaceRole.Panel, SurfaceRole.Chip, SurfaceRole.Sheet -> 0.9f
            SurfaceRole.TopBar, SurfaceRole.Input -> 0.8f
        } * if (borderColor != null) 1.15f else 1f,
    )
    val sheetBelow = if (dark) {
        Color.Black.copy(alpha = 0.42f * design.config.shadowScale.coerceAtMost(1.5f))
    } else {
        lerp(PaperAged, InkNavy, 0.14f).copy(alpha = 0.9f)
    }
    val rule = ruleColor(dark).copy(alpha = (if (dark) 0.07f else 0.28f) * lines)
    val margin = marginColor(dark).copy(alpha = (if (dark) 0.18f else 0.34f) * lines)
    val flap = if (isPrimary) lerp(fill, Color.White, 0.2f) else lerp(paper, scheme.onSurface, if (dark) 0.1f else 0.07f)
    val flapShade = Color.Black.copy(alpha = if (dark) 0.3f else 0.1f)

    val m = modifier
        .then(
            if (stacked) {
                Modifier.drawWithCache {
                    val outline = shape.createOutline(size, layoutDirection, this)
                    val offset = 2.dp.toPx()
                    onDrawBehind { translate(offset, offset) { drawOutline(outline, sheetBelow) } }
                }
            } else {
                Modifier
            },
        )
        .clip(shape)
        .background(paper, shape)
        .drawWithCache {
            val gap = 22.dp.toPx()
            val first = 30.dp.toPx()
            val hair = 0.8.dp.toPx()
            val marginX = 10.dp.toPx()
            val ear = earDp.toPx().coerceAtMost(size.minDimension / 2f)
            val flapPath = Path()
            val shadePath = Path()
            if (ear > 0f) {
                val w = size.width
                flapPath.moveTo(w - ear, 0f)
                flapPath.lineTo(w - ear, ear)
                flapPath.lineTo(w, ear)
                flapPath.close()
                val s = 1.2.dp.toPx()
                shadePath.moveTo(w - ear - s, 0f)
                shadePath.lineTo(w - ear - s, ear + s)
                shadePath.lineTo(w, ear + s)
                shadePath.lineTo(w, ear)
                shadePath.lineTo(w - ear, 0f)
                shadePath.close()
            }
            onDrawBehind {
                if (ruled) {
                    var y = first
                    while (y < size.height - hair) {
                        drawLine(rule, Offset(0f, y), Offset(size.width, y), hair)
                        y += gap
                    }
                    drawLine(margin, Offset(marginX, 0f), Offset(marginX, size.height), 1.dp.toPx())
                }
                if (ear > 0f) {
                    drawPath(shadePath, flapShade)
                    drawPath(flapPath, flap)
                    drawPath(flapPath, edge.copy(alpha = edge.alpha * 0.7f), style = Stroke(width = hair))
                }
            }
        }
        .then(if (edgeWidth > 0.dp) Modifier.border(edgeWidth, edge, shape) else Modifier)
        .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
        .padding(padding)

    Box(m, content = content)
}

/**
 * Hero and status figures are inked rubber stamps (scalloped seal with a faint double inner ring);
 * icon frames and avatars are small index cards with a clean ink edge and a highlighter swipe.
 */
@Composable
internal fun StampBadgeImpl(
    role: BadgeRole,
    fill: Color,
    modifier: Modifier,
    variant: Int,
    borderColor: Color?,
    content: @Composable BoxScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val highlight = design.param(PARAM_HIGHLIGHTER, DEFAULT_HIGHLIGHTER)
    val shape = NotebookPaperSurfaceRenderer.badgeShape(role, variant)
    val stamped = role == BadgeRole.Hero || role == BadgeRole.Status || role == BadgeRole.Watermark
    val faint = role == BadgeRole.Watermark

    // Stamp ink is the fill's own hue pushed toward black (or white on dark fills), like a real seal.
    val stampInk = borderColor ?: lerp(fill, if (fill.luminance() > 0.4f) Color.Black else Color.White, 0.5f)
    val wash = highlighterColor(dark)
    val cardFill = if (role == BadgeRole.Icon) lerp(fill, wash, 0.12f * highlight) else fill
    val edgeWidth = if (borderColor == null && design.config.borderScale <= 0.02f) {
        0.dp
    } else {
        inkWidth(design, if (stamped) 1.4f else 1.1f).coerceAtLeast(0.6.dp)
    }
    val edge = when {
        stamped -> stampInk.copy(alpha = (if (faint) 0.35f else 0.85f) * (0.55f + 0.45f * ink))
        else -> borderColor ?: inkLine(scheme, dark, ink).copy(alpha = 0.8f)
    }
    val ringAlpha = (if (faint) 0.22f else 0.5f) * (0.45f + 0.55f * ink)

    Box(
        modifier = modifier
            .clip(shape)
            .background(cardFill, shape)
            .drawBehind {
                if (size.minDimension <= 0f) return@drawBehind
                if (stamped && size.minDimension >= 34.dp.toPx()) {
                    val w1 = 1.dp.toPx()
                    for (ring in 0..1) {
                        val inset = if (ring == 0) 0.13f else 0.19f
                        val dx = size.width * inset
                        val dy = size.height * inset
                        drawOval(
                            color = stampInk.copy(alpha = if (ring == 0) ringAlpha else ringAlpha * 0.6f),
                            topLeft = Offset(dx, dy),
                            size = Size(size.width - dx * 2f, size.height - dy * 2f),
                            style = Stroke(width = if (ring == 0) w1 else w1 * 0.7f),
                        )
                    }
                } else if (role == BadgeRole.Icon && highlight > 0.04f) {
                    // A single slanted marker swipe across the lower half, as if the icon was highlighted.
                    val band = size.height * 0.34f
                    rotate(-14f) {
                        drawRoundRect(
                            color = wash.copy(alpha = (if (dark) 0.2f else 0.32f) * highlight),
                            topLeft = Offset(-size.width * 0.1f, size.height * 0.54f),
                            size = Size(size.width * 1.2f, band),
                            cornerRadius = CornerRadius(band * 0.3f, band * 0.3f),
                        )
                    }
                }
            }
            .then(if (edgeWidth > 0.dp) Modifier.border(edgeWidth, edge, shape) else Modifier),
        contentAlignment = Alignment.Center,
        content = content,
    )
}

/**
 * Ruled header strip: a double notebook line running under the top bar, a crimson margin tick on
 * the left and a small inked four-point nib star in the middle. Static, as it is always on screen.
 */
@Composable
internal fun RuledHeaderImpl(modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val design = LocalDesign.current
    val dark = scheme.isDark()
    val lines = design.param(PARAM_LINES, DEFAULT_LINES)
    val ink = design.param(PARAM_INK, DEFAULT_INK)
    val rule = ruleColor(dark).copy(alpha = (if (dark) 0.22f else 0.55f) * (0.35f + 0.65f * lines))
    val margin = marginColor(dark).copy(alpha = if (dark) 0.75f else 0.8f)
    val nib = if (dark) highlighterColor(true) else lerp(InkNavy, HighlighterGold, 0.25f)
    val starPath = remember { Path() }

    Canvas(modifier.fillMaxWidth().height(6.dp)) {
        if (size.width <= 0f) return@Canvas
        val inset = 16.dp.toPx()
        val cx = size.width / 2f
        val cy = size.height / 2f
        val gap = 12.dp.toPx()
        val hair = (0.6f + 0.5f * ink).dp.toPx()
        val y1 = 1.4.dp.toPx()
        val y2 = size.height - 1.4.dp.toPx()
        if (cx - gap > inset) {
            for (y in listOf(y1, y2)) {
                drawLine(rule, Offset(inset, y), Offset(cx - gap, y), hair, StrokeCap.Round)
                drawLine(rule, Offset(cx + gap, y), Offset(size.width - inset, y), hair, StrokeCap.Round)
            }
        }
        val tickX = inset + 10.dp.toPx()
        drawLine(margin, Offset(tickX, 0f), Offset(tickX, size.height), 1.2.dp.toPx(), StrokeCap.Round)

        val arm = size.height / 2f + 1.dp.toPx()
        val waist = arm * 0.22f
        starPath.reset()
        starPath.moveTo(cx, cy - arm)
        starPath.quadraticTo(cx + waist, cy - waist, cx + arm, cy)
        starPath.quadraticTo(cx + waist, cy + waist, cx, cy + arm)
        starPath.quadraticTo(cx - waist, cy + waist, cx - arm, cy)
        starPath.quadraticTo(cx - waist, cy - waist, cx, cy - arm)
        starPath.close()
        drawPath(starPath, nib.copy(alpha = 0.92f))
        drawCircle(rule, 0.9.dp.toPx(), Offset(cx - arm - 4.dp.toPx(), cy))
        drawCircle(rule, 0.9.dp.toPx(), Offset(cx + arm + 4.dp.toPx(), cy))
    }
}
