package vitapmate.ui

import androidx.compose.animation.*
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.material3.IconButton as M3IconButton
import androidx.compose.material3.Surface as M3Surface
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.CirclePause
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.X
import vitapmate.core.ClientConfigView
import vitapmate.core.ClientNotice
import vitapmate.core.InstallChannel
import vitapmate.core.NoticeSeverity
import vitapmate.core.PausedScope
import vitapmate.core.VitianStatus
import vitapmate.data.AppStore

/** Opens a notice's sheet; provided by the shell. */
val LocalOpenNotice = staticCompositionLocalOf<((ClientNotice) -> Unit)?> { null }

/** Opens an update link (Play listing or APK page); provided by the shell. */
val LocalOpenUpdateUrl = staticCompositionLocalOf<((String) -> Unit)?> { null }

/** Scopes that a server-wide `vtop_all` pause also covers. `vitian_backup` never falls back. */
private fun coveredByVtopAll(scope: String) =
    scope == "vtop_login" || scope == "vtop_writes" || scope == "background_sync" || scope.startsWith("page:")

fun ClientConfigView.pausedFor(scope: String): PausedScope? =
    pausedScopes.firstOrNull { it.scope == scope }
        ?: if (coveredByVtopAll(scope)) pausedScopes.firstOrNull { it.scope == "vtop_all" } else null

fun ClientConfigView.noticeById(id: String): ClientNotice? =
    allMatchingNotices.firstOrNull { it.id == id } ?: notices.firstOrNull { it.id == id }

fun featureRouteToPageScope(routeId: String): String? = when (routeId) {
    "attendance" -> "page:attendance"
    "timetable" -> "page:timetable"
    "marks" -> "page:marks"
    "exams" -> "page:exams"
    "grades" -> "page:grade_history"
    "calendar" -> "page:academic_calendar"
    "outing" -> "page:outing_general"
    "biometric" -> "page:biometric"
    "coursepage" -> "page:course_page"
    "profile" -> "page:profile"
    else -> null
}

/** The link that fixes [paused]: its own, else the app's update link. Null when there is none. */
internal fun ClientConfigView.updateUrlFor(paused: PausedScope?): String? =
    (paused?.updateUrl ?: update?.updateUrl)?.takeIf { it.isNotBlank() }

private fun ClientConfigView.updateLabel(): String = when (installChannel) {
    InstallChannel.PLAY -> "Update on Google Play"
    InstallChannel.SIDELOAD, InstallChannel.DEBUG -> update?.latestVersion?.let { "Download v$it APK" } ?: "Get update"
}

private val SCOPE_LABELS = mapOf(
    "vtop_login" to "Login",
    "vtop_all" to "All VTOP",
    "vtop_writes" to "Outing requests",
    "background_sync" to "Background sync",
    "vitian_backup" to "VITian backup",
    "page:attendance" to "Attendance",
    "page:timetable" to "Timetable",
    "page:marks" to "Marks",
    "page:exams" to "Exams",
    "page:grade_history" to "Grades",
    "page:academic_calendar" to "Calendar",
    "page:outing_general" to "Outings",
    "page:biometric" to "Biometric",
    "page:course_page" to "Course page",
    "page:profile" to "Profile",
)

internal fun scopeLabel(scope: String): String = SCOPE_LABELS[scope]
    ?: scope.removePrefix("page:").replace('_', ' ').replaceFirstChar { it.uppercase() }

@Composable
private fun NoticeSeverity.look(): Pair<ImageVector, Tone> = AppTheme.tones.let { t ->
    when (this) {
        NoticeSeverity.DANGER -> Lucide.TriangleAlert to t.danger
        NoticeSeverity.WARNING -> Lucide.TriangleAlert to t.warning
        NoticeSeverity.INFO -> Lucide.Info to t.accentTone
    }
}

private val NoticeSeverity.label get() = when (this) {
    NoticeSeverity.DANGER -> "Important"
    NoticeSeverity.WARNING -> "Heads up"
    NoticeSeverity.INFO -> "Notice"
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ClientNoticeBanner(
    notice: ClientNotice,
    onDetails: () -> Unit,
    onDismiss: (() -> Unit)?,
    modifier: Modifier = Modifier,
    onUpdate: (() -> Unit)? = null,
) {
    val (icon, tone) = notice.severity.look()
    FoldingBanner("notice", notice.id, icon, tone, notice.title, notice.shortMessage, modifier, onDismiss = onDismiss) {
        Text(notice.shortMessage, style = MaterialTheme.typography.bodyMedium)
        if (notice.updatedAt > 0u) {
            Text(
                "Updated ${ago(notice.updatedAt.toLong())}",
                Modifier.padding(top = Space.xs),
                style = MaterialTheme.typography.bodySmall,
                color = tone.onSubtle.copy(alpha = 0.75f),
            )
        }
        BannerActions {
            onUpdate?.let {
                Button(it, Modifier.testTag("notice.update"), size = ButtonSize.Sm, prefix = Lucide.Download) { Text("Update", maxLines = 1) }
            }
            TextButton(onDetails, Modifier.testTag("notice.details"), contentPadding = ButtonDefaults.TextButtonContentPadding) {
                Text("Details", color = tone.onSubtle, maxLines = 1)
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PausedScopeBanner(
    paused: PausedScope,
    onUpdate: (() -> Unit)?,
    onDetails: (() -> Unit)?,
    onCheckAgain: (() -> Unit)?,
    modifier: Modifier = Modifier,
    savedAt: Long? = null,
) {
    val tone = if (paused.fixBuild != null) AppTheme.tones.danger else AppTheme.tones.warning
    val saved = savedAt?.takeIf { it > 0 }
    val preview = saved?.let { "Saved copy · ${ago(it)}" } ?: "Tap for details"
    FoldingBanner("paused", paused.scope, Lucide.CirclePause, tone, paused.title, preview, modifier, onUpdatePill = onUpdate) {
        Text(paused.message, style = MaterialTheme.typography.bodyMedium)
        saved?.let {
            Text(
                "Showing your saved copy (${ago(it)}).",
                Modifier.padding(top = Space.xs),
                style = MaterialTheme.typography.bodySmall,
                color = tone.onSubtle.copy(alpha = 0.75f),
            )
        }
        BannerActions {
            onUpdate?.let {
                Button(it, Modifier.testTag("paused.update"), size = ButtonSize.Sm, prefix = Lucide.Download) { Text("Update", maxLines = 1) }
            }
            val pad = ButtonDefaults.TextButtonContentPadding
            onDetails?.let {
                TextButton(it, Modifier.testTag("paused.details"), contentPadding = pad) { Text("Read note", color = tone.onSubtle, maxLines = 1) }
            }
            onCheckAgain?.let {
                TextButton(it, Modifier.testTag("paused.check"), contentPadding = pad) {
                    Text("Check again", color = tone.onSubtle.copy(alpha = 0.8f), maxLines = 1)
                }
            }
        }
    }
}

private val BannerIcon = 18.dp

/**
 * A status card folded to one row so the page under it keeps its room; tapping the row reveals
 * [body]. Folded, [onUpdatePill] shows as a small pill so the fix stays one tap away.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FoldingBanner(
    tag: String,
    key: String,
    icon: ImageVector,
    tone: Tone,
    title: String,
    preview: String,
    modifier: Modifier,
    onUpdatePill: (() -> Unit)? = null,
    onDismiss: (() -> Unit)? = null,
    body: @Composable ColumnScope.() -> Unit,
) {
    var expanded by rememberSaveable(key) { mutableStateOf(false) }
    val haptics = rememberHaptics()
    val motion = MaterialTheme.motionScheme
    val turn by animateFloatAsState(if (expanded) 180f else 0f, motion.fastEffectsSpec(), label = "$tag-chevron")
    M3Surface(modifier.fillMaxWidth().testTag("$tag.banner"), MaterialTheme.shapes.extraLarge, tone.subtle, tone.onSubtle) {
        Column {
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(onClickLabel = if (expanded) "Hide details" else "Show details", role = Role.Button) {
                        haptics.tick()
                        expanded = !expanded
                    }
                    .semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" }
                    .testTag("$tag.toggle")
                    .heightIn(min = 56.dp)
                    .padding(start = Space.lg, end = if (onDismiss == null) Space.md else 0.dp, top = Space.sm, bottom = Space.sm),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(icon, null, Modifier.size(BannerIcon), tint = tone.base)
                Spacer(Modifier.width(Space.md))
                Column(Modifier.weight(1f)) {
                    Text(
                        title,
                        style = MaterialTheme.typography.titleSmallEmphasized,
                        maxLines = if (expanded) 3 else 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    AnimatedVisibility(!expanded) {
                        Text(
                            preview,
                            style = MaterialTheme.typography.bodySmall,
                            color = tone.onSubtle.copy(alpha = 0.75f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                onUpdatePill?.let { AnimatedVisibility(!expanded) { UpdatePill(it, tone, Modifier.padding(start = Space.sm).testTag("$tag.update.compact")) } }
                Icon(
                    Lucide.ChevronDown,
                    null,
                    Modifier.padding(horizontal = Space.sm).size(20.dp).rotate(turn),
                    tint = tone.onSubtle.copy(alpha = 0.8f),
                )
                onDismiss?.let {
                    M3IconButton(it, Modifier.testTag("$tag.dismiss")) { Icon(Lucide.X, "Dismiss", Modifier.size(BannerIcon)) }
                }
            }
            AnimatedVisibility(
                expanded,
                enter = expandVertically(motion.fastSpatialSpec()) + fadeIn(motion.fastEffectsSpec()),
                exit = shrinkVertically(motion.fastSpatialSpec()) + fadeOut(motion.fastEffectsSpec()),
            ) {
                // Lines the body up with the title, past the icon.
                Column(Modifier.padding(start = Space.lg + BannerIcon + Space.md, end = Space.lg, bottom = Space.sm), content = body)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun UpdatePill(onClick: () -> Unit, tone: Tone, modifier: Modifier = Modifier) {
    M3Surface(
        onClick,
        modifier,
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.surfaceContainerHighest.copy(alpha = 0.6f),
        contentColor = tone.onSubtle,
    ) {
        Row(Modifier.padding(horizontal = Space.md, vertical = Space.xs), verticalAlignment = Alignment.CenterVertically) {
            Icon(Lucide.Download, null, Modifier.size(14.dp))
            Spacer(Modifier.width(Space.xs))
            Text("Update", style = MaterialTheme.typography.labelMediumEmphasized, maxLines = 1)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun BannerActions(content: @Composable FlowRowScope.() -> Unit) = FlowRow(
    Modifier.padding(top = Space.sm),
    horizontalArrangement = Arrangement.spacedBy(Space.xs),
    verticalArrangement = Arrangement.spacedBy(Space.xs),
    itemVerticalAlignment = Alignment.CenterVertically,
    content = content,
)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun LoginPausedCard(
    paused: PausedScope,
    config: ClientConfigView,
    onUpdate: () -> Unit,
    onReadNote: (() -> Unit)?,
    onCheckAgain: () -> Unit,
    modifier: Modifier = Modifier,
    checking: Boolean = false,
) {
    val needsUpdate = paused.fixBuild != null
    val tone = if (needsUpdate) AppTheme.tones.danger else AppTheme.tones.warning
    val canUpdate = needsUpdate || config.update?.updateAvailable == true || paused.updateUrl != null
    M3Surface(modifier.fillMaxWidth().testTag("login.paused"), MaterialTheme.shapes.extraLarge, tone.subtle, tone.onSubtle) {
        Column(Modifier.padding(Space.lg)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                StatusChip(if (needsUpdate) "VTOP UPDATE · PAUSED" else "SIGN-IN PAUSED", tone, icon = Lucide.CirclePause, solid = true)
                Spacer(Modifier.weight(1f))
                onReadNote?.let {
                    M3Surface(
                        it,
                        Modifier.testTag("login.paused.note"),
                        shape = MaterialTheme.shapes.extraLarge,
                        color = MaterialTheme.colorScheme.surfaceContainerHighest.copy(alpha = 0.6f),
                        contentColor = tone.onSubtle,
                    ) {
                        Row(Modifier.padding(horizontal = Space.md, vertical = Space.xs), verticalAlignment = Alignment.CenterVertically) {
                            Icon(Lucide.Info, null, Modifier.size(14.dp))
                            Spacer(Modifier.width(Space.xs))
                            Text("Read note", style = MaterialTheme.typography.labelMediumEmphasized)
                        }
                    }
                }
            }
            Spacer(Modifier.height(Space.md))
            Text(paused.title, style = MaterialTheme.typography.titleLargeEmphasized)
            Spacer(Modifier.height(Space.xs))
            Text(paused.message, style = MaterialTheme.typography.bodyMedium)
            Spacer(Modifier.height(Space.lg))
            if (canUpdate) {
                Button(
                    onUpdate,
                    Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("login.paused.update"),
                    prefix = Lucide.Download,
                ) { Text(config.updateLabel(), style = MaterialTheme.typography.titleSmall) }
                Spacer(Modifier.height(Space.xs))
            }
            TextButton(
                onCheckAgain,
                Modifier.align(Alignment.CenterHorizontally).testTag("login.paused.check"),
                enabled = !checking,
            ) {
                if (checking) LoadingIndicator(Modifier.size(ButtonDefaults.IconSize))
                else Icon(Lucide.RefreshCw, null, Modifier.size(ButtonDefaults.IconSize), tint = tone.onSubtle)
                Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                Text(if (checking) "Checking…" else "Check again", color = tone.onSubtle)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalLayoutApi::class)
@Composable
fun ClientNoticeSheet(
    notice: ClientNotice,
    config: ClientConfigView,
    onDismiss: () -> Unit,
    onUpdate: (String) -> Unit,
    onOpenVtop: (() -> Unit)? = null,
) {
    val (icon, tone) = notice.severity.look()
    val tones = AppTheme.tones
    val scheme = MaterialTheme.colorScheme
    val linked = config.pausedScopes.firstOrNull { it.noticeId == notice.id }
    val updateUrl = config.updateUrlFor(linked)
    val updateTarget = updateUrl?.takeIf { config.update?.updateAvailable == true || notice.belowBuild != null }
    val pausedLabels = (config.pausedScopes.map { it.scope } + notice.affectedScopes).distinct().map(::scopeLabel).distinct()
    val vitian = AppStore.view.vitian
    val working = buildList {
        add("Saved data")
        if (config.pausedFor("vitian_backup") == null && vitian.enabled && vitian.status is VitianStatus.Connected) add("VITian backup")
    }
    AppSheet(onDismiss, "notice.sheet") {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = Space.xl).padding(bottom = Space.xl),
            verticalArrangement = Arrangement.spacedBy(Space.md),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                StatusChip(notice.severity.label, tone, icon = icon)
                if (notice.updatedAt > 0u) {
                    Text(ago(notice.updatedAt.toLong()), style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
                }
            }
            Text(notice.title, style = MaterialTheme.typography.headlineSmallEmphasized)
            Text(notice.body.ifBlank { notice.shortMessage }, style = MaterialTheme.typography.bodyLarge, color = scheme.onSurfaceVariant)
            if (pausedLabels.isNotEmpty()) {
                ChipGroup("Paused on this version", pausedLabels, if (linked?.fixBuild != null) tones.danger else tones.warning)
                ChipGroup("Still working", working, tones.success)
            }
            if (config.appBuild > 0u) {
                val fix = linked?.fixBuild ?: notice.belowBuild
                Text(
                    "Installed: ${config.appVersion.ifBlank { "build" }} (${config.appBuild})" + (fix?.let { " · Fix in: $it" } ?: ""),
                    Modifier.fillMaxWidth().background(scheme.surfaceContainerHighest, MaterialTheme.shapes.medium).padding(horizontal = Space.md, vertical = Space.sm),
                    style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                    color = scheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(Space.xs))
            if (updateTarget != null) {
                Button(
                    { onUpdate(updateTarget) },
                    Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("notice.sheet.update"),
                    prefix = Lucide.Download,
                ) { Text(config.updateLabel(), style = MaterialTheme.typography.titleSmall) }
            }
            val actionUrl = notice.actionUrl?.takeIf { it.isNotBlank() }
            if (actionUrl != null) {
                Button(
                    { onUpdate(actionUrl) },
                    Modifier.fillMaxWidth().testTag("notice.sheet.action"),
                    variant = if (updateTarget != null) ButtonVariant.Tonal else ButtonVariant.Primary,
                    prefix = Lucide.ExternalLink,
                ) { Text(notice.actionLabel?.ifBlank { null } ?: "Open link") }
            }
            onOpenVtop?.let {
                Button(it, Modifier.fillMaxWidth().testTag("notice.sheet.vtop"), variant = ButtonVariant.Outline, prefix = Lucide.ExternalLink) {
                    Text("Open VTOP in browser")
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ChipGroup(title: String, labels: List<String>, tone: Tone) {
    Column(verticalArrangement = Arrangement.spacedBy(Space.xs)) {
        Text(title, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.xs), verticalArrangement = Arrangement.spacedBy(Space.xs)) {
            labels.forEach { StatusChip(it, tone) }
        }
    }
}
