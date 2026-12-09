package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.material3.IconButton as M3IconButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.CirclePause
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.Wrench
import com.composables.icons.lucide.X
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.ClientConfigView
import vitapmate.core.ClientNotice
import vitapmate.core.NoticeSeverity
import vitapmate.core.PausedScope
import vitapmate.core.StatusFixAction
import vitapmate.core.VitianStatus
import vitapmate.data.AppStore
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.SurfaceRole

/** Opens a notice's sheet; provided by the shell. */
val LocalOpenNotice = staticCompositionLocalOf<((ClientNotice) -> Unit)?> { null }

/** Opens an update link (Play listing or APK page); provided by the shell. */
val LocalOpenUpdateUrl = staticCompositionLocalOf<((String) -> Unit)?> { null }

/** Opens a paused scope's status sheet; provided by the shell. */
val LocalOpenPaused = staticCompositionLocalOf<((PausedScope) -> Unit)?> { null }

// All pause rules, route scopes, labels and fix actions are pre-evaluated in Rust (`vmate-domain`).
fun ClientConfigView.pausedFor(scope: String): PausedScope? = when (scope) {
    "vtop_login" -> loginPaused
    "vtop_writes" -> writesPaused
    else -> pausedScopes.firstOrNull { it.scope == scope }
        ?: if (scope.startsWith("page:") || scope == "background_sync") {
            pausedScopes.firstOrNull { it.scope == "vtop_all" }
        } else {
            null
        }
}

fun ClientConfigView.pausedForRoute(routeId: String): PausedScope? =
    pagePauses.firstOrNull { it.routeId == routeId }?.paused

fun ClientConfigView.noticeById(id: String): ClientNotice? =
    allMatchingNotices.firstOrNull { it.id == id } ?: notices.firstOrNull { it.id == id }

enum class ConfigCheckState { Idle, Checking, StillPaused, Cleared }

class ConfigCheckHandle(val state: ConfigCheckState, val check: () -> Unit)

/** How long "checked just now" stays true before the line goes quiet again. */
private const val CHECKED_FRESH_MS = 60_000L

/**
 * "Check again" for a paused [scope]: refreshes the server config and says whether the pause is
 * still on. [onCleared] runs once the pause lifts, also when the new config lands a moment later.
 */
@Composable
fun rememberConfigCheck(scope: String?, onCleared: (() -> Unit)? = null): ConfigCheckHandle {
    val coroutines = rememberCoroutineScope()
    var state by remember(scope) { mutableStateOf(ConfigCheckState.Idle) }
    val cleared by rememberUpdatedState(onCleared)
    LaunchedEffect(state, scope) {
        if (state != ConfigCheckState.StillPaused) return@LaunchedEffect
        // The config push can trail the refresh call by a frame or two; catch it if it lifts.
        val lifted = scope != null && withTimeoutOrNull(CHECKED_FRESH_MS) {
            snapshotFlow { AppStore.view.clientConfig.pausedFor(scope) == null }.first { it }
        } == true
        if (lifted) {
            state = ConfigCheckState.Cleared
            cleared?.invoke()
        } else {
            state = ConfigCheckState.Idle
        }
    }
    return ConfigCheckHandle(state) {
        if (state != ConfigCheckState.Checking) coroutines.launch {
            state = ConfigCheckState.Checking
            // Offline or server down: the pause stays, and the line says so.
            orNull { coreFlow("config.refresh") { c, f -> c.refreshClientConfig(f) } }
            if (scope != null && AppStore.view.clientConfig.pausedFor(scope) == null) {
                state = ConfigCheckState.Cleared
                cleared?.invoke()
            } else {
                state = ConfigCheckState.StillPaused
            }
        }
    }
}

private const val STILL_PAUSED = "Still paused · checked just now"

/** A status's colours: the strip [fill], the [badge] tone and shape [variant], and text colours. */
private class StatusLook(
    val fill: Color,
    val badge: Tone,
    val variant: Int,
    val icon: ImageVector,
    val title: Color,
    val subtitle: Color,
)

// Badge variants (BadgeRole.Status): 0 Cookie9 (update, info), 1 Sunny (maintenance), 2 Burst (danger).
@Composable
private fun ClientNotice.look(): StatusLook {
    val t = AppTheme.tones
    val scheme = MaterialTheme.colorScheme
    return when {
        fixAction is StatusFixAction.Update -> t.accentTone.let { StatusLook(it.subtle, it, 0, Lucide.Download, it.onSubtle, it.onSubtle) }
        severity == NoticeSeverity.DANGER -> t.danger.let { StatusLook(it.subtle, it, 2, Lucide.TriangleAlert, it.onSubtle, it.onSubtle) }
        severity == NoticeSeverity.WARNING -> t.warning.let { StatusLook(it.subtle, it, 1, Lucide.TriangleAlert, it.onSubtle, it.onSubtle) }
        else -> StatusLook(AppTheme.colors.card, t.accentTone, 0, Lucide.Info, scheme.onSurface, scheme.onSurfaceVariant)
    }
}

@Composable
private fun PausedScope.look(): StatusLook {
    val tone = statusTone(fixAction)
    return if (fixAction is StatusFixAction.Update) StatusLook(tone.subtle, tone, 0, Lucide.Download, tone.onSubtle, tone.onSubtle)
    else StatusLook(tone.subtle, tone, 1, Lucide.Wrench, tone.onSubtle, tone.onSubtle)
}

/** An update is good news (accent); anything that only waits on the server is maintenance (warning). */
@Composable
internal fun statusTone(fix: StatusFixAction?): Tone =
    if (fix is StatusFixAction.Update) AppTheme.tones.accentTone else AppTheme.tones.warning

private val NoticeSeverity.label get() = when (this) {
    NoticeSeverity.DANGER -> "Important"
    NoticeSeverity.WARNING -> "Heads up"
    NoticeSeverity.INFO -> "Notice"
}

private val StatusIcon = 20.dp
private val StatusBadge = 40.dp

/** A one-row status card: badge, title, one line of detail, and at most one trailing control. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun StatusStrip(
    tag: String,
    look: StatusLook,
    title: String,
    subtitle: String,
    onClick: (() -> Unit)?,
    modifier: Modifier,
    trailingIsIcon: Boolean = false,
    trailing: @Composable () -> Unit,
) {
    val design = AppTheme.design
    design.surface.Container(
        role = SurfaceRole.Card,
        modifier = modifier.fillMaxWidth().testTag("$tag.banner"),
        shape = design.surface.containerShape(SurfaceRole.Card, design.shapes.extraLargeIncreased),
        fill = look.fill,
        borderColor = null,
        onClick = onClick,
        padding = PaddingValues(start = Space.sm, end = if (trailingIsIcon) 0.dp else Space.md, top = Space.sm, bottom = Space.sm),
    ) {
        Row(Modifier.heightIn(min = StatusBadge), verticalAlignment = Alignment.CenterVertically) {
            design.surface.Badge(BadgeRole.Status, look.badge.base, Modifier.size(StatusBadge), variant = look.variant) {
                Icon(look.icon, null, Modifier.size(StatusIcon), tint = look.fill)
            }
            Spacer(Modifier.width(Space.md))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmallEmphasized, color = look.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (subtitle.isNotBlank()) {
                    Text(subtitle, style = MaterialTheme.typography.bodySmall, color = look.subtitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            Spacer(Modifier.width(Space.sm))
            trailing()
        }
    }
}

@Composable
private fun StripChevron(color: Color) = Icon(Lucide.ChevronRight, null, Modifier.size(20.dp), tint = color)

@Composable
fun ClientNoticeBanner(
    notice: ClientNotice,
    onDetails: () -> Unit,
    onDismiss: (() -> Unit)?,
    modifier: Modifier = Modifier,
    onUpdate: (() -> Unit)? = null,
    queuedCount: Int = 0,
) {
    val look = notice.look()
    TrackScreenUpdateOffer("notice.${notice.id}", onUpdate != null)
    val queued = if (queuedCount > 0) " · +$queuedCount notice${if (queuedCount > 1) "s" else ""}" else ""
    val subtitle = (notice.etaShort ?: notice.shortMessage) + queued
    StatusStrip("notice", look, notice.title, subtitle, onDetails, modifier, trailingIsIcon = onUpdate == null && onDismiss != null) {
        when {
            onUpdate != null -> Button(onUpdate, Modifier.testTag("notice.update"), size = ButtonSize.Sm) { Text("Update", maxLines = 1) }
            onDismiss != null -> M3IconButton(onDismiss, Modifier.size(48.dp).testTag("notice.dismiss")) {
                Icon(Lucide.X, "Dismiss", Modifier.size(18.dp), tint = look.subtitle)
            }
            else -> StripChevron(look.subtitle)
        }
    }
}

@Composable
fun PausedScopeBanner(
    paused: PausedScope,
    onUpdate: (() -> Unit)?,
    onDetails: (() -> Unit)?,
    onCheckAgain: (() -> Unit)?,
    modifier: Modifier = Modifier,
    savedAt: Long? = null,
    checkedJustNow: Boolean = false,
) {
    val look = paused.look()
    val update = onUpdate.takeIf { paused.fixAction is StatusFixAction.Update }
    TrackScreenUpdateOffer("paused.${paused.scope}", update != null)
    val openPaused = LocalOpenPaused.current
    val tap = onDetails ?: openPaused?.let { open -> { open(paused) } } ?: onCheckAgain
    val subtitle = listOfNotNull(
        if (checkedJustNow) "Checked just now" else paused.etaShort,
        savedAt?.takeIf { it > 0 }?.let { "Saved ${ago(it)}" },
    ).joinToString(" · ").ifEmpty { paused.message }
    StatusStrip("paused", look, paused.title, subtitle, tap, modifier) {
        if (update != null) Button(update, Modifier.testTag("paused.update"), size = ButtonSize.Sm) { Text("Update", maxLines = 1) }
        else StripChevron(look.subtitle)
    }
}

/** The login screen's card when signing in is paused on this version. */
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
    checkResult: String? = null,
) {
    val isUpdate = paused.fixAction is StatusFixAction.Update
    val tone = statusTone(paused.fixAction)
    val design = AppTheme.design
    TrackScreenUpdateOffer("login.paused.${paused.scope}", isUpdate)
    design.surface.Container(
        role = SurfaceRole.Card,
        modifier = modifier.fillMaxWidth().testTag("login.paused"),
        shape = design.surface.containerShape(SurfaceRole.Card, design.shapes.extraLargeIncreased),
        fill = tone.subtle,
        borderColor = null,
        onClick = null,
        padding = PaddingValues(Space.lg),
    ) {
        Column {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.md)) {
                design.surface.Badge(BadgeRole.Status, tone.base, Modifier.size(StatusBadge), variant = if (isUpdate) 0 else 1) {
                    Icon(if (isUpdate) Lucide.Download else Lucide.Wrench, null, Modifier.size(StatusIcon), tint = tone.subtle)
                }
                StatusChip(if (isUpdate) "Update needed" else "Maintenance", tone)
            }
            Spacer(Modifier.height(Space.md))
            Text(paused.title, style = MaterialTheme.typography.titleLargeEmphasized, color = tone.onSubtle)
            Spacer(Modifier.height(Space.xs))
            Text(paused.message, style = MaterialTheme.typography.bodyMedium, color = tone.onSubtle)
            paused.etaDetail?.let {
                Spacer(Modifier.height(Space.md))
                EtaPill(it, tone)
            }
            Spacer(Modifier.height(Space.lg))
            if (isUpdate) {
                Button(
                    onUpdate,
                    Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("login.paused.update"),
                    prefix = Lucide.Download,
                ) { Text(config.updateButtonLabel.ifBlank { "Update" }, style = MaterialTheme.typography.titleSmall) }
            } else {
                Button(
                    onCheckAgain.takeIf { !checking },
                    Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("login.paused.check"),
                    prefix = Lucide.RefreshCw.takeIf { !checking },
                ) {
                    if (checking) LoadingIndicator(Modifier.size(ButtonDefaults.IconSize))
                    Text(if (checking) "Checking…" else "Check again", style = MaterialTheme.typography.titleSmall)
                }
            }
            checkResult?.let {
                Text(
                    it,
                    Modifier.fillMaxWidth().padding(top = Space.sm).testTag("login.paused.result"),
                    style = MaterialTheme.typography.labelMedium,
                    color = tone.onSubtle,
                    textAlign = TextAlign.Center,
                )
            }
            onReadNote?.let {
                Button(
                    it,
                    Modifier.align(Alignment.CenterHorizontally).padding(top = Space.xs).testTag("login.paused.note"),
                    variant = ButtonVariant.Ghost,
                    size = ButtonSize.Sm,
                ) { Text("Read note") }
            }
        }
    }
}

/** A clean inset row with a clock and when the pause is expected to lift. */
@Composable
private fun EtaPill(text: String, tone: Tone, modifier: Modifier = Modifier) {
    Row(
        modifier
            .background(MaterialTheme.colorScheme.surfaceContainerLowest, AppTheme.shapes.pill)
            .padding(horizontal = Space.md, vertical = Space.sm),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Space.sm),
    ) {
        Icon(Lucide.Clock, null, Modifier.size(16.dp), tint = tone.base)
        Text(text, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface)
    }
}

@Composable
fun ClientNoticeSheet(
    notice: ClientNotice,
    config: ClientConfigView,
    onDismiss: () -> Unit,
    onUpdate: (String) -> Unit,
    onOpenVtop: (() -> Unit)? = null,
) {
    val look = notice.look()
    val linked = config.pausedScopes.firstOrNull { it.noticeId == notice.id }
    val isUpdate = notice.fixAction is StatusFixAction.Update
    StatusSheet(
        tag = "notice.sheet",
        chip = if (isUpdate) "Update needed" else notice.severity.label,
        tone = look.badge,
        chipIcon = look.icon,
        updatedAt = notice.updatedAt,
        title = notice.title,
        body = notice.body.ifBlank { notice.shortMessage },
        etaDetail = notice.etaDetail,
        paused = notice.affectedScopeLabels,
        fixAction = notice.fixAction,
        checkScope = linked?.scope ?: notice.affectedScopes.firstOrNull(),
        // An info notice with nothing paused has nothing to check.
        canCheck = linked != null || notice.affectedScopes.isNotEmpty(),
        fixBuild = linked?.fixBuild ?: notice.belowBuild,
        config = config,
        onUpdate = onUpdate,
        onOpenVtop = onOpenVtop.takeIf { notice.isVtopScope },
        onCleared = onDismiss,
    )
}

@Composable
fun PausedStatusSheet(
    paused: PausedScope,
    config: ClientConfigView,
    onDismiss: () -> Unit,
    onUpdate: (String) -> Unit,
    onOpenVtop: (() -> Unit)? = null,
    onCleared: (() -> Unit)? = null,
) {
    val look = paused.look()
    val note = paused.noticeId?.let(config::noticeById)
    StatusSheet(
        tag = "paused.sheet",
        chip = if (paused.fixAction is StatusFixAction.Update) "Update needed" else "Maintenance",
        tone = look.badge,
        chipIcon = look.icon,
        updatedAt = note?.updatedAt ?: 0u,
        title = paused.title,
        body = note?.body?.ifBlank { null } ?: paused.message,
        etaDetail = paused.etaDetail,
        paused = listOf(paused.label),
        fixAction = paused.fixAction,
        checkScope = paused.scope,
        canCheck = true,
        fixBuild = paused.fixBuild,
        config = config,
        onUpdate = onUpdate,
        onOpenVtop = onOpenVtop.takeIf { paused.isVtopScope },
        onCleared = {
            onCleared?.invoke()
            onDismiss()
        },
        onDismiss = onDismiss,
    )
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun StatusSheet(
    tag: String,
    chip: String,
    tone: Tone,
    chipIcon: ImageVector,
    updatedAt: ULong,
    title: String,
    body: String,
    etaDetail: String?,
    paused: List<String>,
    fixAction: StatusFixAction,
    checkScope: String?,
    canCheck: Boolean,
    fixBuild: ULong?,
    config: ClientConfigView,
    onUpdate: (String) -> Unit,
    onOpenVtop: (() -> Unit)?,
    onCleared: () -> Unit,
    onDismiss: () -> Unit = onCleared,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val check = rememberConfigCheck(checkScope, onCleared)
    val vitian = AppStore.view.vitian
    val working = buildList {
        add("Saved data")
        if (config.pausedFor("vitian_backup") == null && vitian.enabled && vitian.status is VitianStatus.Connected) add("VITian backup")
    }
    TrackScreenUpdateOffer("sheet.update", fixAction is StatusFixAction.Update)
    AppSheet(onDismiss, tag) {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = Space.xl).padding(bottom = Space.xl),
            verticalArrangement = Arrangement.spacedBy(Space.md),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                StatusChip(chip, tone, icon = chipIcon)
                if (updatedAt > 0u) {
                    Text(ago(updatedAt.toLong()), style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
                }
            }
            Text(title, style = MaterialTheme.typography.headlineSmallEmphasized)
            Text(body, style = MaterialTheme.typography.bodyLarge, color = scheme.onSurfaceVariant)
            StatusRow(fixAction, etaDetail, check.state, tone)
            if (paused.isNotEmpty()) {
                CapabilityCard(
                    listOf(
                        Triple(Lucide.CirclePause, tones.warning.base, "Paused" to paused),
                        Triple(Lucide.CircleCheck, tones.success.base, "Still working" to working),
                    ),
                )
            }
            Spacer(Modifier.height(Space.xs))
            val big = Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight)
            when (fixAction) {
                is StatusFixAction.Update -> Button(
                    { onUpdate(fixAction.url) },
                    big.testTag("notice.sheet.update"),
                    prefix = Lucide.Download,
                ) { Text(fixAction.label.ifBlank { config.updateButtonLabel.ifBlank { "Update" } }, style = MaterialTheme.typography.titleSmall) }
                is StatusFixAction.Link -> Button(
                    { onUpdate(fixAction.url) },
                    big.testTag("notice.sheet.action"),
                    prefix = Lucide.ExternalLink,
                ) { Text(fixAction.label.ifBlank { "Open link" }, style = MaterialTheme.typography.titleSmall) }
                StatusFixAction.Wait -> if (canCheck) {
                    val checking = check.state == ConfigCheckState.Checking
                    Button(
                        check.check.takeIf { !checking },
                        big.testTag("notice.sheet.check"),
                        prefix = Lucide.RefreshCw.takeIf { !checking },
                    ) {
                        if (checking) LoadingIndicator(Modifier.size(ButtonDefaults.IconSize))
                        Text(if (checking) "Checking…" else "Check again", style = MaterialTheme.typography.titleSmall)
                    }
                }
            }
            onOpenVtop?.let {
                Button(it, Modifier.fillMaxWidth().testTag("notice.sheet.vtop"), variant = ButtonVariant.Outline, prefix = Lucide.ExternalLink) {
                    Text("Open VTOP in browser")
                }
            }
            val version = config.appVersion.ifBlank { null }
            if (version != null) {
                Text(
                    "Vitap Mate $version" + (fixBuild?.let { " · Fix in build $it" } ?: ""),
                    Modifier.fillMaxWidth(),
                    style = MaterialTheme.typography.labelSmall,
                    color = scheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

/** When it ends, or that an update fixes it; "Check again" feedback lands here too. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun StatusRow(fix: StatusFixAction, etaDetail: String?, check: ConfigCheckState, tone: Tone) {
    val headline = etaDetail ?: if (fix is StatusFixAction.Update) "Fixed in the latest version" else null
    val feedback = when (check) {
        ConfigCheckState.Checking -> "Checking…"
        ConfigCheckState.StillPaused -> STILL_PAUSED
        ConfigCheckState.Idle, ConfigCheckState.Cleared -> null
    }
    if (headline == null && feedback == null) return
    val design = AppTheme.design
    val scheme = MaterialTheme.colorScheme
    design.surface.Container(
        role = SurfaceRole.Tile,
        modifier = Modifier.fillMaxWidth().testTag("status.row"),
        shape = design.shapes.largeIncreased,
        fill = AppTheme.colors.card,
        borderColor = null,
        onClick = null,
        padding = PaddingValues(Space.md),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.md)) {
            Box(Modifier.size(StatusBadge).background(tone.subtle, CircleShape), Alignment.Center) {
                if (check == ConfigCheckState.Checking) LoadingIndicator(Modifier.size(24.dp), color = tone.base)
                else Icon(if (fix is StatusFixAction.Update && etaDetail == null) Lucide.Download else Lucide.Clock, null, Modifier.size(StatusIcon), tint = tone.base)
            }
            Column(Modifier.weight(1f)) {
                headline?.let { Text(it, style = MaterialTheme.typography.titleSmallEmphasized) }
                feedback?.let {
                    Text(
                        it,
                        Modifier.testTag("status.feedback"),
                        style = if (headline == null) MaterialTheme.typography.titleSmallEmphasized else MaterialTheme.typography.bodySmall,
                        color = if (headline == null) scheme.onSurface else scheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

/** "Paused" and "Still working" as two grouped rows, so the student sees the blast radius at a glance. */
@Composable
private fun CapabilityCard(rows: List<Triple<ImageVector, Color, Pair<String, List<String>>>>) {
    val shapes = AppTheme.shapes
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxWidth().testTag("status.capabilities"),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        rows.forEachIndexed { i, (icon, tint, row) ->
            val (label, items) = row
            val big = shapes.cornerRadius(20.dp)
            val small = shapes.cornerRadius(4.dp)
            val shape = RoundedCornerShape(
                topStart = if (i == 0) big else small,
                topEnd = if (i == 0) big else small,
                bottomStart = if (i == rows.lastIndex) big else small,
                bottomEnd = if (i == rows.lastIndex) big else small,
            )
            Row(
                Modifier.fillMaxWidth().background(AppTheme.colors.card, shape).padding(horizontal = Space.lg, vertical = Space.md),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.md),
            ) {
                Icon(icon, null, Modifier.size(18.dp), tint = tint)
                Text(label, style = MaterialTheme.typography.labelLarge, color = scheme.onSurfaceVariant)
                Text(
                    items.joinToString(", "),
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.bodyMedium,
                    color = scheme.onSurface,
                    textAlign = TextAlign.End,
                )
            }
        }
    }
}
