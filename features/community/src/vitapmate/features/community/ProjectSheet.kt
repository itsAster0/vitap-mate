package vitapmate.features.community

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowUpRight
import com.composables.icons.lucide.CodeXml
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Globe
import com.composables.icons.lucide.KeyRound
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Shapes
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.UserRound
import com.composables.icons.lucide.Wrench
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.CommunityPage
import vitapmate.core.CommunityProject
import vitapmate.data.AppCore
import vitapmate.data.orNull
import vitapmate.observability.flow
import vitapmate.ui.AppSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.rememberOpenLink
import vitapmate.ui.system.BadgeRole

private const val MODE_DETAILS = "details"
private const val MODE_CONFIRM = "confirm"

internal class ProjectOpener(
    private val openAction: (CommunityProject) -> Unit,
    private val detailsAction: (CommunityProject) -> Unit,
    private val sheetContent: @Composable () -> Unit,
) {
    fun open(project: CommunityProject) = openAction(project)
    fun details(project: CommunityProject) = detailsAction(project)

    @Composable
    fun Sheet() = sheetContent()
}

private fun CommunityPage.findProject(id: String): CommunityProject? {
    if (top?.id == id) return top
    for (section in sections) {
        for (row in section.rows) {
            for (project in row.projects) {
                if (project.id == id) return project
            }
        }
    }
    return more.firstOrNull { it.id == id }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun rememberProjectOpener(
    page: CommunityPage?,
    remember: Boolean = true,
    votes: CommunityVotes? = null,
): ProjectOpener {
    val scope = rememberCoroutineScope()
    val openLink = rememberOpenLink()
    var sheetProjectId by rememberSaveable { mutableStateOf<String?>(null) }
    var sheetMode by rememberSaveable { mutableStateOf(MODE_DETAILS) }
    var busy by remember { mutableStateOf(false) }

    val activeProject = remember(page, sheetProjectId) {
        val id = sheetProjectId ?: return@remember null
        page?.findProject(id)
    }

    LaunchedEffect(page, sheetProjectId, activeProject) {
        if (sheetProjectId != null && page != null && activeProject == null) {
            sheetProjectId = null
        }
    }

    fun requestOpen(project: CommunityProject) {
        if (busy) return
        if (!remember) {
            sheetProjectId = project.id
            sheetMode = MODE_CONFIRM
            return
        }
        busy = true
        scope.launch {
            try {
                val allowed = flow("community.open") { f ->
                    val core = orNull { AppCore.await() } ?: return@flow false
                    orNull { withContext(Dispatchers.IO) { core.openCommunity(f, project.id, project.url, agreed = false) } } == true
                }
                if (allowed) {
                    sheetProjectId = null
                    openLink(project.openUrl)
                } else {
                    sheetProjectId = project.id
                    sheetMode = MODE_CONFIRM
                }
            } finally {
                busy = false
            }
        }
    }

    fun confirmOpen(project: CommunityProject) {
        if (busy) return
        if (!remember) {
            sheetProjectId = null
            openLink(project.openUrl)
            return
        }
        busy = true
        scope.launch {
            try {
                val allowed = flow("community.open") { f ->
                    val core = orNull { AppCore.await() } ?: return@flow false
                    orNull { withContext(Dispatchers.IO) { core.openCommunity(f, project.id, project.url, agreed = true) } } == true
                }
                sheetProjectId = null
                if (allowed) openLink(project.openUrl)
            } finally {
                busy = false
            }
        }
    }

    return remember(scope, openLink, remember, votes, activeProject, sheetMode, busy) {
        ProjectOpener(
            openAction = ::requestOpen,
            detailsAction = { project ->
                sheetProjectId = project.id
                sheetMode = MODE_DETAILS
            },
            sheetContent = {
                val project = activeProject ?: return@ProjectOpener
                AppSheet(
                    onDismiss = { sheetProjectId = null },
                    tag = "community.sheet",
                    slimHandle = true,
                ) {
                    if (sheetMode == MODE_CONFIRM) {
                        FirstOpenSheetContent(
                            project = project,
                            onConfirm = { confirmOpen(project) },
                            onDismiss = { sheetProjectId = null },
                        )
                    } else {
                        DetailsSheetContent(
                            project = project,
                            votes = votes,
                            onOpen = { requestOpen(project) },
                            onSource = project.sourceUrl?.let { url -> { openLink(project.sourceOpenUrl ?: url) } },
                        )
                    }
                }
            },
        )
    }
}

@Composable
private fun SheetProjectHeader(
    project: CommunityProject,
    silent: Boolean = false,
) {
    val scheme = MaterialTheme.colorScheme
    val heroShape = AppTheme.design.surface.badgeShape(BadgeRole.Hero, project.variant)
    val watermarkShape = AppTheme.design.surface.badgeShape(BadgeRole.Watermark)
    val rowModifier = Modifier
        .fillMaxWidth()
        .heightIn(min = 136.dp)
        .then(if (silent) Modifier.clearAndSetSemantics {} else Modifier)

    Box(rowModifier) {
        Box(
            Modifier
                .align(Alignment.CenterStart)
                .offset(x = (-24).dp)
                .size(176.dp)
                .background(scheme.surfaceContainerHigh, watermarkShape)
                .clearAndSetSemantics {},
        )
        Row(
            Modifier.fillMaxWidth().padding(vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(18.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ProjectPicture(
                project = project,
                modifier = Modifier.size(128.dp),
                shape = heroShape,
            )
            Column(
                Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(kindIcon(project.kindLabel), null, Modifier.size(18.dp), tint = scheme.primary)
                    Text(
                        project.kindLabel,
                        style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
                        color = scheme.primary,
                    )
                }
                Text(
                    "Made by ${project.maker}",
                    style = MaterialTheme.typography.bodyMedium,
                    color = scheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun DetailsSheetContent(
    project: CommunityProject,
    votes: CommunityVotes?,
    onOpen: () -> Unit,
    onSource: (() -> Unit)?,
) {
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(start = 20.dp, end = 20.dp, bottom = 24.dp),
    ) {
        SheetProjectHeader(project = project)
        Spacer(Modifier.height(14.dp))
        Text(
            project.name,
            style = MaterialTheme.typography.headlineSmall.copy(fontWeight = FontWeight.ExtraBold),
            color = scheme.onSurface,
            modifier = Modifier.semantics { heading() },
        )
        if (project.description.isNotBlank()) {
            Spacer(Modifier.height(10.dp))
            Text(
                project.description,
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
            )
        }
        Spacer(Modifier.height(14.dp))
        Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Lucide.ExternalLink, null, Modifier.size(16.dp), tint = scheme.onSurfaceVariant)
            Text(
                "Opens ${project.host}",
                style = MaterialTheme.typography.bodySmall,
                color = scheme.onSurfaceVariant,
            )
        }
        Spacer(Modifier.height(10.dp))
        StudentNote(Modifier.padding(horizontal = 0.dp))
        Spacer(Modifier.height(16.dp))
        if (onSource != null) {
            Button(
                onPress = onOpen,
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("community.sheet.open"),
                variant = ButtonVariant.Primary,
                prefix = Lucide.ArrowUpRight,
            ) {
                Text(project.openLabel)
            }
            Spacer(Modifier.height(10.dp))
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (votes != null) {
                    SheetUpvoteButton(
                        project = project,
                        votes = votes,
                        modifier = Modifier.weight(1f),
                    )
                }
                Button(
                    onPress = onSource,
                    modifier = Modifier.weight(1f).heightIn(min = 48.dp).testTag("community.sheet.source"),
                    variant = ButtonVariant.Tonal,
                    prefix = Lucide.CodeXml,
                ) {
                    Text("Source code")
                }
            }
        } else if (votes != null) {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Button(
                    onPress = onOpen,
                    modifier = Modifier.weight(1f).heightIn(min = 48.dp).testTag("community.sheet.open"),
                    variant = ButtonVariant.Primary,
                    prefix = Lucide.ArrowUpRight,
                ) {
                    Text(project.openLabel)
                }
                SheetUpvoteButton(
                    project = project,
                    votes = votes,
                )
            }
        } else {
            Button(
                onPress = onOpen,
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("community.sheet.open"),
                variant = ButtonVariant.Primary,
                prefix = Lucide.ArrowUpRight,
            ) {
                Text(project.openLabel)
            }
        }
    }
}

@Composable
private fun FirstOpenSheetContent(
    project: CommunityProject,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(start = 20.dp, end = 20.dp, bottom = 24.dp),
    ) {
        // Header stays silent in first-open mode so TalkBack reads the title first.
        SheetProjectHeader(project = project, silent = true)
        Spacer(Modifier.height(14.dp))
        Text(
            "Open ${project.name}?",
            style = MaterialTheme.typography.headlineSmall.copy(fontWeight = FontWeight.ExtraBold),
            color = scheme.onSurface,
            modifier = Modifier.semantics { heading() }.testTag("community.first_open.title"),
        )
        Spacer(Modifier.height(16.dp))
        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
            FirstOpenRow(Lucide.UserRound, "Made by a student, not by Vitap Mate.", bold = false)
            FirstOpenRow(Lucide.ExternalLink, "It opens outside this app, at ${project.host}.", bold = false)
            FirstOpenRow(Lucide.KeyRound, "Never enter your VTOP password there.", bold = true)
        }
        Spacer(Modifier.height(22.dp))
        Button(
            onPress = onConfirm,
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("community.first_open.open"),
            variant = ButtonVariant.Primary,
            prefix = Lucide.ArrowUpRight,
        ) {
            Text("Open")
        }
        Spacer(Modifier.height(8.dp))
        Button(
            onPress = onDismiss,
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag("community.first_open.cancel"),
            variant = ButtonVariant.Tonal,
        ) {
            Text("Not now")
        }
    }
}

@Composable
private fun FirstOpenRow(icon: ImageVector, text: String, bold: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(40.dp).background(scheme.secondaryContainer, CircleShape).clearAndSetSemantics {},
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, null, Modifier.size(20.dp), tint = scheme.onSecondaryContainer)
        }
        Text(
            text,
            Modifier.weight(1f),
            style = MaterialTheme.typography.bodyMedium.copy(
                fontWeight = if (bold) FontWeight.SemiBold else FontWeight.Normal,
            ),
            color = if (bold) scheme.onSurface else scheme.onSurfaceVariant,
        )
    }
}

private fun kindIcon(kindLabel: String): ImageVector = when (kindLabel) {
    "App" -> Lucide.Smartphone
    "Website" -> Lucide.Globe
    "Tool" -> Lucide.Wrench
    else -> Lucide.Shapes
}
