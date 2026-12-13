package vitapmate.features.community

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Plus
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.withContext
import vitapmate.core.CommunityPage
import vitapmate.core.CommunityProject
import vitapmate.core.LiveTopic
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.LocalPageVisible
import vitapmate.data.attempt
import vitapmate.data.orNull
import vitapmate.data.rememberLive
import vitapmate.observability.flow
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.safeDiscordUrl
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.tappable

@Composable
fun CommunityMoreCard(onSeeAll: () -> Unit) {
    val serverConfigured = AppStore.view.features.serverConfigured
    if (!serverConfigured) return

    val visible = LocalPageVisible.current
    var page by remember { mutableStateOf<CommunityPage?>(null) }
    var fetchedOnce by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        val core = orNull { AppCore.await() } ?: return@LaunchedEffect
        orNull { withContext(Dispatchers.IO) { core.cachedCommunity() } }?.let { page = it }
    }

    val change = if (visible) rememberLive(LiveTopic.COMMUNITY, fetchedOnce).value else 0

    LaunchedEffect(visible, change) {
        if (!visible) return@LaunchedEffect
        if (fetchedOnce && change == 0) return@LaunchedEffect
        flow("more.community") { f ->
            val core = orNull { AppCore.await() } ?: return@flow
            if (page == null) {
                orNull { withContext(Dispatchers.IO) { core.cachedCommunity() } }?.let { page = it }
            }
            attempt { withContext(Dispatchers.IO) { core.fetchCommunity(f) } }
                .onSuccess {
                    page = it
                    fetchedOnce = true
                }
        }
    }

    val current = page ?: return
    if (!current.showOnMore) return
    val discordUrl = safeDiscordUrl(AppStore.view.discordUrl)
    val canInvite = current.apply != null && discordUrl != null
    if (current.more.isEmpty() && !canInvite) return

    val votes = rememberCommunityVotes(page = current, enabled = true)
    val opener = rememberProjectOpener(page = current, remember = true, votes = votes)
    val scheme = MaterialTheme.colorScheme
    val cardShape = RoundedCornerShape(AppTheme.shapes.cornerRadius(28.dp))

    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .testTag("more.community"),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "Community projects",
                Modifier.weight(1f).semantics { heading() },
                style = MaterialTheme.typography.titleSmall,
                color = scheme.primary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Box(
                Modifier
                    .heightIn(min = 48.dp)
                    .clip(RoundedCornerShape(AppTheme.shapes.cornerRadius(16.dp)))
                    .tappable(onSeeAll, "See all", Role.Button)
                    .padding(horizontal = 12.dp)
                    .testTag("more.community.see_all"),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    "See all",
                    style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                    color = scheme.primary,
                )
            }
        }

        Surface(
            modifier = Modifier
                .fillMaxWidth()
                .clip(cardShape)
                .tappable(onSeeAll, "Community projects", Role.Button)
                .testTag("more.community.card"),
            shape = cardShape,
            color = AppTheme.colors.card,
        ) {
            if (current.more.isNotEmpty()) {
                val first = current.more.first()
                val rest = current.more.drop(1).take(4)
                Column(Modifier.fillMaxWidth().padding(14.dp)) {
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        ProjectPicture(
                            project = first,
                            modifier = Modifier.size(76.dp),
                            shape = AppTheme.design.surface.badgeShape(BadgeRole.Hero, first.variant),
                        )
                        Column(Modifier.weight(1f)) {
                            Text(
                                first.name,
                                style = MaterialTheme.typography.titleMedium.copy(fontSize = 18.sp, fontWeight = FontWeight.ExtraBold),
                                color = scheme.onSurface,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (first.description.isNotBlank()) {
                                Spacer(Modifier.height(3.dp))
                                Text(
                                    first.description,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = scheme.onSurfaceVariant,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        MoreOpenButton(first = first, onOpen = { opener.open(first) })
                    }
                    if (rest.isNotEmpty()) {
                        Spacer(Modifier.height(14.dp))
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = if (rest.size == 4) Arrangement.SpaceBetween else Arrangement.spacedBy(12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            rest.forEach { project ->
                                MoreIconButton(project = project, onOpen = { opener.open(project) })
                            }
                        }
                    }
                }
            } else {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        Modifier
                            .size(56.dp)
                            .background(scheme.primaryContainer, AppTheme.design.surface.badgeShape(BadgeRole.Hero, 0))
                            .clearAndSetSemantics {},
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(Lucide.Plus, null, Modifier.size(24.dp), tint = scheme.onPrimaryContainer)
                    }
                    Column(Modifier.weight(1f)) {
                        Text(
                            "Be the first",
                            style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.Bold),
                            color = scheme.onSurface,
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            "Made by VIT-AP students",
                            style = MaterialTheme.typography.bodySmall,
                            color = scheme.onSurfaceVariant,
                        )
                    }
                    Icon(Lucide.ChevronRight, null, tint = scheme.onSurfaceVariant)
                }
            }
        }
    }

    opener.Sheet()
}

@Composable
private fun MoreOpenButton(
    first: CommunityProject,
    onOpen: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val colors = rememberProjectColors(first.tint)
    val themed = remember(first.tint, scheme, colors) {
        if (first.tint == null) scheme
        else scheme.copy(secondaryContainer = colors.container, onSecondaryContainer = colors.onContainer)
    }
    MaterialTheme(colorScheme = themed) {
        Button(
            onPress = onOpen,
            modifier = Modifier
                .heightIn(min = 48.dp)
                .semantics { contentDescription = "Open ${first.name}" }
                .testTag("more.community.open.${first.id}"),
            variant = ButtonVariant.Tonal,
        ) {
            Text("Open")
        }
    }
}

@Composable
private fun MoreIconButton(
    project: CommunityProject,
    onOpen: () -> Unit,
) {
    val iconShape = RoundedCornerShape(AppTheme.shapes.cornerRadius(16.dp))
    Box(
        Modifier
            .size(58.dp)
            .clip(iconShape)
            .tappable(onOpen, "Open ${project.name}", Role.Button)
            .semantics { contentDescription = project.name }
            .testTag("more.community.icon.${project.id}"),
    ) {
        ProjectPicture(
            project = project,
            modifier = Modifier.fillMaxSize(),
            shape = iconShape,
        )
    }
}
