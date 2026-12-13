package vitapmate.features.community

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.composables.icons.lucide.ArrowUpRight
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Plus
import vitapmate.core.CommunityProject
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.readableOn
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.tappable

private val TOP_NAME_SIZES = intArrayOf(44, 36, 30, 24)

internal fun topNameSize(longestWordFits: (Int) -> Boolean, lines: (Int) -> Int): Int =
    TOP_NAME_SIZES.firstOrNull { size -> longestWordFits(size) && lines(size) <= 3 } ?: 24

@Composable
internal fun TopProject(
    project: CommunityProject,
    votes: CommunityVotes,
    onDetails: () -> Unit,
    onOpen: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = rememberProjectColors(project.tint)
    val count = votes.countOf(project)
    val summary = remember(project, count) { projectCardSummary(project, count) }
    val heroShape = AppTheme.design.surface.badgeShape(BadgeRole.Hero, project.variant)

    TopHeroContainer(
        fill = colors.accent,
        onFill = colors.onAccent,
        modifier = modifier
            .tappable(onDetails, "See details", Role.Button)
            .semantics(mergeDescendants = false) { contentDescription = summary }
            .testTag("community.top.${project.id}"),
        artwork = {
            ProjectPicture(
                project = project,
                modifier = Modifier.size(204.dp),
                shape = heroShape,
            )
        },
        headline = { widthPx ->
            AdaptiveTopName(
                text = project.name,
                widthPx = widthPx,
                color = colors.onAccent,
            )
        },
        button = {
            Row(
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TopHeroButton(
                    fill = colors.accent,
                    onFill = colors.onAccent,
                    label = project.openLabel,
                    contentDesc = "Open ${project.name}",
                    icon = Lucide.ArrowUpRight,
                    tag = "community.top.open.${project.id}",
                    onClick = onOpen,
                )
                HeroUpvotePill(
                    project = project,
                    votes = votes,
                    fill = colors.accent,
                    onFill = colors.onAccent,
                )
            }
        },
    )
}

@Composable
internal fun TopInvite(
    onAdd: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val fill = scheme.primary
    val onFill = remember(fill, scheme.onPrimary) { readableOn(fill, scheme.onPrimary) }
    val heroShape = AppTheme.design.surface.badgeShape(BadgeRole.Hero, 0)

    TopHeroContainer(
        fill = fill,
        onFill = onFill,
        modifier = modifier.testTag("community.top.invite"),
        artwork = {
            Box(
                Modifier
                    .size(204.dp)
                    .background(onFill, heroShape)
                    .clearAndSetSemantics {},
                contentAlignment = Alignment.Center,
            ) {
                Icon(Lucide.Plus, null, Modifier.size(84.dp), tint = fill)
            }
        },
        headline = { widthPx ->
            AdaptiveTopName(
                text = "Be\nthe\nfirst",
                widthPx = widthPx,
                color = onFill,
            )
        },
        button = {
            TopHeroButton(
                fill = fill,
                onFill = onFill,
                label = "Add your project",
                contentDesc = "Add your project on Discord",
                icon = Lucide.Plus,
                tag = "community.top.invite.button",
                onClick = onAdd,
            )
        },
    )
}

@Composable
private fun TopHeroContainer(
    fill: Color,
    onFill: Color,
    modifier: Modifier = Modifier,
    artwork: @Composable () -> Unit,
    headline: @Composable (widthPx: Int) -> Unit,
    button: @Composable () -> Unit,
) {
    val corner = AppTheme.shapes.cornerRadius(36.dp)
    val shape = RoundedCornerShape(bottomStart = corner, bottomEnd = corner)
    val watermarkShape = AppTheme.design.surface.badgeShape(BadgeRole.Watermark)
    val watermarkColor = remember(fill, onFill) { lerp(fill, onFill, 0.14f) }
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val topBarOffset = statusTop + 56.dp

    Box(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(fill),
        contentAlignment = Alignment.TopCenter,
    ) {
        BoxWithConstraints(
            Modifier
                .fillMaxWidth()
                .widthIn(max = 640.dp)
                .heightIn(min = topBarOffset + 236.dp),
        ) {
            val density = LocalDensity.current
            // Watermark and shaped project artwork sit on the right half, bleeding softly off-edge.
            Box(
                Modifier
                    .align(Alignment.TopEnd)
                    .offset(x = 64.dp, y = statusTop - 10.dp)
                    .size(286.dp)
                    .background(watermarkColor, watermarkShape)
                    .clearAndSetSemantics {},
            )
            Box(
                Modifier
                    .align(Alignment.TopEnd)
                    .offset(x = 34.dp, y = statusTop + 34.dp)
                    .clearAndSetSemantics {},
            ) {
                artwork()
            }

            val halfWidthDp = (maxWidth * 0.54f).coerceAtLeast(140.dp)
            val halfWidthPx = with(density) { (halfWidthDp - 20.dp).coerceAtLeast(100.dp).roundToPx() }
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(start = 20.dp, top = topBarOffset + 14.dp, end = 20.dp, bottom = 18.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                Box(Modifier.width(halfWidthDp - 20.dp)) {
                    headline(halfWidthPx)
                }
                button()
            }
        }
    }
}

@Composable
private fun AdaptiveTopName(
    text: String,
    widthPx: Int,
    color: Color,
) {
    val base = MaterialTheme.typography.displaySmall.copy(
        fontWeight = FontWeight.ExtraBold,
        letterSpacing = (-0.045).sp,
    )
    val measurer = rememberTextMeasurer()
    val longestWord = remember(text) {
        text.split(Regex("\\s+")).maxByOrNull { it.length }.orEmpty()
    }
    val chosenSp = remember(text, longestWord, widthPx, base) {
        if (widthPx <= 0) 24
        else topNameSize(
            longestWordFits = { sp ->
                if (longestWord.isEmpty()) true
                else {
                    val style = topNameStyle(base, sp)
                    val measured = measurer.measure(
                        text = longestWord,
                        style = style,
                        maxLines = 1,
                        softWrap = false,
                        constraints = Constraints(maxWidth = widthPx),
                    )
                    !measured.hasVisualOverflow
                }
            },
            lines = { sp ->
                val style = topNameStyle(base, sp)
                measurer.measure(
                    text = text,
                    style = style,
                    maxLines = 4,
                    constraints = Constraints(maxWidth = widthPx),
                ).lineCount
            },
        )
    }
    Text(
        text = text,
        style = topNameStyle(base, chosenSp),
        color = color,
        maxLines = 3,
        overflow = TextOverflow.Ellipsis,
    )
}

private fun topNameStyle(base: TextStyle, sp: Int): TextStyle = base.copy(
    fontSize = sp.sp,
    lineHeight = (sp * 0.96f).sp,
)

@Composable
private fun TopHeroButton(
    fill: Color,
    onFill: Color,
    label: String,
    contentDesc: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    tag: String,
    onClick: () -> Unit,
) {
    val swapped = MaterialTheme.colorScheme.copy(
        primary = onFill,
        onPrimary = fill,
    )
    MaterialTheme(colorScheme = swapped) {
        Button(
            onPress = onClick,
            modifier = Modifier
                .heightIn(min = 48.dp)
                .semantics { contentDescription = contentDesc }
                .testTag(tag),
            variant = ButtonVariant.Primary,
            prefix = icon,
        ) {
            Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
