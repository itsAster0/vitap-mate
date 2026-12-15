package vitapmate.features.community

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.composables.icons.lucide.ArrowUpRight
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Lucide
import vitapmate.core.CommunityApply
import vitapmate.core.CommunityProject
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.DiscordIcon
import vitapmate.ui.readableOn
import vitapmate.ui.rememberProjectPicture
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.seededColorScheme
import vitapmate.ui.tappable

internal data class ProjectColors(
    val container: Color,
    val onContainer: Color,
    val accent: Color,
    val onAccent: Color,
    val shapeTone: Color,
)

@Composable
internal fun rememberProjectColors(tint: UInt?): ProjectColors {
    val scheme = MaterialTheme.colorScheme
    val dark = AppTheme.colors.dark
    return remember(tint, scheme, dark) {
        if (tint == null) {
            val accent = scheme.primary
            val onAccent = readableOn(accent, scheme.onPrimary)
            ProjectColors(
                container = scheme.primaryContainer,
                onContainer = readableOn(scheme.primaryContainer, scheme.onPrimaryContainer),
                accent = accent,
                onAccent = onAccent,
                shapeTone = lerp(scheme.primaryContainer, accent, 0.24f),
            )
        } else {
            val seed = Color(0xFF000000L or tint.toLong())
            val (tinted, _) = seededColorScheme(seed, dark = dark)
            val accent = tinted.primary
            val onAccent = readableOn(accent, tinted.onPrimary)
            ProjectColors(
                container = tinted.primaryContainer,
                onContainer = readableOn(tinted.primaryContainer, tinted.onPrimaryContainer),
                accent = accent,
                onAccent = onAccent,
                shapeTone = lerp(tinted.primaryContainer, accent, 0.24f),
            )
        }
    }
}

@Composable
internal fun ProjectPicture(
    project: CommunityProject,
    modifier: Modifier = Modifier,
    shape: Shape? = null,
) {
    val colors = rememberProjectColors(project.tint)
    val bitmap = rememberProjectPicture(project.icon)
    val pictureAlpha by animateFloatAsState(if (bitmap != null) 1f else 0f, label = "projectPicture")
    val badgeShape = AppTheme.design.surface.badgeShape(BadgeRole.Hero, project.variant)
    val clipped = if (shape != null) modifier.clip(shape) else modifier.clipToBounds()

    Box(
        clipped
            .background(colors.container)
            .drawWithCache {
                val side = minOf(size.width, size.height) * 0.76f
                val outline = badgeShape.createOutline(Size(side, side), layoutDirection, this)
                val left = (size.width - side) / 2f
                val top = (size.height - side) / 2f
                onDrawBehind {
                    translate(left, top) { drawOutline(outline, colors.shapeTone) }
                }
            }
            .clearAndSetSemantics {},
        contentAlignment = Alignment.Center,
    ) {
        Text(
            project.initial,
            style = MaterialTheme.typography.headlineLarge.copy(fontWeight = FontWeight.ExtraBold),
            color = colors.onContainer,
            maxLines = 1,
            softWrap = false,
        )
        if (bitmap != null) {
            Image(
                bitmap = bitmap,
                contentDescription = null,
                modifier = Modifier.fillMaxSize().alpha(pictureAlpha),
                contentScale = ContentScale.Crop,
            )
        }
    }
}

internal fun projectCardSummary(project: CommunityProject, upvotes: UInt = project.upvotes): String = buildString {
    append(project.name)
    append(", ")
    append(project.kindLabel)
    append(", made by ")
    append(project.maker)
    if (upvotes > 0u) {
        append(", ")
        append(if (upvotes == 1u) "1 upvote" else "$upvotes upvotes")
    }
    if (project.description.isNotBlank()) {
        append(", ")
        append(project.description)
    }
}

@Composable
internal fun PictureCard(
    project: CommunityProject,
    votes: CommunityVotes,
    onDetails: () -> Unit,
    onOpen: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val cardShape = RoundedCornerShape(AppTheme.shapes.cornerRadius(26.dp))
    val count = votes.countOf(project)
    val summary = remember(project, count) { projectCardSummary(project, count) }

    Surface(
        modifier = modifier.clip(cardShape).testTag("community.card.${project.id}"),
        shape = cardShape,
        color = AppTheme.colors.card,
    ) {
        Box(Modifier.fillMaxWidth()) {
            Column(Modifier.fillMaxWidth()) {
                Column(
                    Modifier
                        .fillMaxWidth()
                        .tappable(onDetails, "See details", Role.Button)
                        .clearAndSetSemantics { contentDescription = summary },
                ) {
                    ProjectPicture(
                        project = project,
                        modifier = Modifier.fillMaxWidth().height(120.dp),
                    )
                    Column(Modifier.fillMaxWidth().padding(start = 12.dp, top = 12.dp, end = 12.dp, bottom = 10.dp)) {
                        Text(
                            project.name,
                            style = MaterialTheme.typography.titleSmall.copy(fontSize = 15.5.sp, fontWeight = FontWeight.Bold),
                            color = scheme.onSurface,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            project.description,
                            style = MaterialTheme.typography.bodySmall,
                            color = scheme.onSurfaceVariant,
                            minLines = 2,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Box(Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, bottom = 12.dp)) {
                    CardOpenButton(
                        project = project,
                        label = "Open",
                        onOpen = onOpen,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
            OverlayUpvotePill(
                project = project,
                votes = votes,
                modifier = Modifier.align(Alignment.TopEnd),
            )
        }
    }
}

@Composable
internal fun WideCard(
    project: CommunityProject,
    votes: CommunityVotes,
    onDetails: () -> Unit,
    onOpen: () -> Unit,
    modifier: Modifier = Modifier,
    highlightQuery: String = "",
) {
    val scheme = MaterialTheme.colorScheme
    val cardShape = RoundedCornerShape(AppTheme.shapes.cornerRadius(26.dp))
    val count = votes.countOf(project)
    val summary = remember(project, count) { projectCardSummary(project, count) }
    val largeText = LocalDensity.current.fontScale > 1.3f

    Surface(
        modifier = modifier.fillMaxWidth().clip(cardShape).testTag("community.card.${project.id}"),
        shape = cardShape,
        color = AppTheme.colors.card,
    ) {
        if (largeText) {
            Column(Modifier.fillMaxWidth()) {
                Column(
                    Modifier
                        .fillMaxWidth()
                        .tappable(onDetails, "See details", Role.Button)
                        .clearAndSetSemantics { contentDescription = summary },
                ) {
                    Row(
                        Modifier.fillMaxWidth().padding(end = 16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        ProjectPicture(
                            project = project,
                            modifier = Modifier.size(112.dp),
                            shape = RoundedCornerShape(bottomEnd = AppTheme.shapes.cornerRadius(22.dp)),
                        )
                        HighlightedText(
                            project.name,
                            highlightQuery,
                            style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.Bold),
                            color = scheme.onSurface,
                            modifier = Modifier.weight(1f).padding(vertical = 10.dp),
                            highlightWeight = FontWeight.Bold,
                            maxLines = 3,
                        )
                    }
                    if (project.description.isNotBlank()) {
                        HighlightedText(
                            project.description,
                            highlightQuery,
                            style = MaterialTheme.typography.bodyMedium,
                            color = scheme.onSurfaceVariant,
                            modifier = Modifier.padding(start = 16.dp, top = 10.dp, end = 16.dp),
                        )
                    }
                    if (highlightQuery.isNotBlank()) {
                        MatchedMaker(project, highlightQuery, Modifier.padding(start = 16.dp, top = 6.dp, end = 16.dp))
                    }
                }
                Row(
                    Modifier.fillMaxWidth().padding(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CardOpenButton(
                        project = project,
                        label = project.openLabel,
                        onOpen = onOpen,
                        modifier = Modifier.weight(1f),
                    )
                    CardUpvotePill(project = project, votes = votes)
                }
            }
        } else {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val pictureWidth = if (maxWidth < 340.dp) 104.dp else 132.dp
                Row(
                    Modifier
                        .fillMaxWidth()
                        .height(IntrinsicSize.Min)
                        .heightIn(min = 132.dp)
                        .tappable(onDetails, "See details", Role.Button)
                        .semantics { contentDescription = summary },
                ) {
                    ProjectPicture(project = project, modifier = Modifier.width(pictureWidth).fillMaxHeight())
                    Column(
                        Modifier.weight(1f).fillMaxHeight().padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(Modifier.fillMaxWidth().clearAndSetSemantics {}) {
                            HighlightedText(
                                project.name,
                                highlightQuery,
                                style = MaterialTheme.typography.titleMedium.copy(fontSize = 16.sp, fontWeight = FontWeight.Bold),
                                color = scheme.onSurface,
                                highlightWeight = FontWeight.Bold,
                                maxLines = 1,
                            )
                            if (project.description.isNotBlank()) {
                                Spacer(Modifier.height(2.dp))
                                HighlightedText(
                                    project.description,
                                    highlightQuery,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = scheme.onSurfaceVariant,
                                    maxLines = 2,
                                )
                            }
                            if (highlightQuery.isNotBlank()) {
                                MatchedMaker(project, highlightQuery, Modifier.padding(top = 4.dp))
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            CardOpenButton(
                                project = project,
                                label = project.openLabel,
                                onOpen = onOpen,
                                modifier = Modifier.weight(1f),
                            )
                            CardUpvotePill(project = project, votes = votes)
                        }
                    }
                }
            }
        }
    }
}

/** Who made the project, and its site when that is what the search matched. */
@Composable
private fun MatchedMaker(project: CommunityProject, query: String, modifier: Modifier) {
    val (text, ranges) = remember(project, query) {
        val (line, matches) = makerHighlight(project.maker, project.host, query)
        AnnotatedString(line) to matches
    }
    HighlightedText(
        text,
        ranges,
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier,
        maxLines = 2,
    )
}

@Composable
private fun CardOpenButton(
    project: CommunityProject,
    label: String,
    onOpen: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val colors = rememberProjectColors(project.tint)
    val themed = remember(project.tint, scheme, colors) {
        if (project.tint == null) scheme
        else scheme.copy(secondaryContainer = colors.container, onSecondaryContainer = colors.onContainer)
    }
    MaterialTheme(colorScheme = themed) {
        Button(
            onPress = onOpen,
            modifier = modifier
                .heightIn(min = 48.dp)
                .semantics { contentDescription = "Open ${project.name}" }
                .testTag("community.open.${project.id}"),
            variant = ButtonVariant.Tonal,
            prefix = Lucide.ArrowUpRight,
        ) {
            Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
internal fun AddProjectBox(
    apply: CommunityApply,
    onAdd: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(AppTheme.shapes.cornerRadius(26.dp))
    Surface(
        modifier = modifier.fillMaxWidth().testTag("community.apply"),
        shape = shape,
        color = scheme.secondaryContainer,
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier
                    .size(44.dp)
                    .background(scheme.primaryContainer, AppTheme.design.surface.badgeShape(BadgeRole.Avatar))
                    .clearAndSetSemantics {},
                contentAlignment = Alignment.Center,
            ) {
                Icon(DiscordIcon, null, Modifier.size(20.dp), tint = scheme.onPrimaryContainer)
            }
            Column(Modifier.weight(1f)) {
                Text(
                    apply.title,
                    style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.Bold),
                    color = scheme.onSecondaryContainer,
                )
                if (apply.body.isNotBlank()) {
                    Spacer(Modifier.height(2.dp))
                    Text(
                        apply.body,
                        style = MaterialTheme.typography.bodySmall,
                        color = scheme.onSecondaryContainer.copy(alpha = 0.85f),
                    )
                }
            }
            Button(
                onPress = onAdd,
                modifier = Modifier
                    .heightIn(min = 48.dp)
                    .semantics { contentDescription = "Add your project on Discord" }
                    .testTag("community.apply.button"),
                variant = ButtonVariant.Primary,
            ) {
                Text("Add")
            }
        }
    }
}

@Composable
internal fun StudentNote(modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Icon(
            Lucide.Info,
            contentDescription = null,
            modifier = Modifier.padding(top = 2.dp).size(16.dp),
            tint = scheme.onSurfaceVariant,
        )
        Text(
            "Made by students, not by Vitap Mate. Never enter your VTOP password on other sites.",
            style = MaterialTheme.typography.bodySmall,
            color = scheme.onSurfaceVariant,
        )
    }
}
