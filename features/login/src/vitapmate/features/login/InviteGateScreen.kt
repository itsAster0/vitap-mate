package vitapmate.features.login

import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import com.composables.icons.lucide.CloudOff
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Github
import com.composables.icons.lucide.Globe
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Instagram
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.LogOut
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Pin
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.TriangleAlert
import kotlinx.coroutines.launch
import vitapmate.core.InviteFailureKind
import vitapmate.core.InviteStatus
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.data.problemOf
import vitapmate.data.signOut
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.DiscordIcon
import vitapmate.ui.IconAction
import vitapmate.ui.Space
import vitapmate.ui.ThemeBadge
import vitapmate.ui.ToastTone
import vitapmate.ui.copyText
import vitapmate.ui.rememberHaptics
import vitapmate.ui.safeDiscordUrl
import vitapmate.ui.showToast
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.tappable

private const val INSTAGRAM_URL = "https://www.instagram.com/itsaster0/"
private const val WEBSITE_URL = "https://aster0.dev/vitapmate"
private const val GITHUB_URL = "https://github.com/itsAster0/vitap-mate"

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun InviteGateScreen(status: InviteStatus) {
    val scheme = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    var retrying by remember { mutableStateOf(false) }
    var openingDemo by remember { mutableStateOf(false) }

    fun retry() {
        if (retrying) return
        retrying = true
        scope.launch {
            attempt { coreFlow("access.retry") { core, f -> core.retryAccessCheck(f) } }
            retrying = false
        }
    }

    fun openDemo() {
        if (openingDemo) return
        openingDemo = true
        scope.launch {
            var flowId = ""
            attempt {
                coreFlow("invite.demo") { core, f ->
                    flowId = f
                    core.enterDemoPreview(f)
                }
            }.onFailure { e ->
                showToast("Couldn't open demo", problemOf(e, flowId, server = true).message)
            }
            openingDemo = false
        }
    }

    Box(
        Modifier.fillMaxSize().background(scheme.background).safeDrawingPadding().testTag("screen.invite_gate"),
        contentAlignment = Alignment.TopCenter,
    ) {
        Column(
            Modifier.widthIn(max = 460.dp).fillMaxSize().padding(horizontal = Space.xl, vertical = Space.xl),
        ) {
            Column(
                Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
            ) {
                AnimatedContent(status, label = "invite-gate-status") { current ->
                    when (current) {
                        InviteStatus.Checking -> CheckingContent()
                        is InviteStatus.NotInvited -> NotInvitedContent(current.regno, current.message, safeDiscordUrl(current.discordUrl))
                        is InviteStatus.Verifying -> VerifyingContent(current.regno)
                        is InviteStatus.Failed -> FailedContent(current.regno, current.message, current.kind)
                    }
                }
            }
            Spacer(Modifier.height(Space.lg))
            if (status is InviteStatus.NotInvited) {
                ContactLinks(safeDiscordUrl(status.discordUrl))
                Spacer(Modifier.height(Space.md))
                Button(
                    if (openingDemo) null else ::openDemo,
                    Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("invite.demo"),
                    prefix = if (openingDemo) null else Lucide.Sparkles,
                ) {
                    if (openingDemo) {
                        LoadingIndicator(Modifier.size(22.dp))
                        Text("Opening demo…", style = MaterialTheme.typography.titleSmall)
                    } else {
                        Text("Try demo", style = MaterialTheme.typography.titleSmall)
                    }
                }
                Spacer(Modifier.height(Space.sm))
            }
            val signInAgain = (status as? InviteStatus.Failed)?.kind == InviteFailureKind.SIGN_IN_AGAIN
            if (status is InviteStatus.Failed && !signInAgain) {
                Button(
                    if (retrying) null else ::retry,
                    Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("invite.retry"),
                    prefix = if (retrying) null else Lucide.RefreshCw,
                ) {
                    if (retrying) {
                        LoadingIndicator(Modifier.size(22.dp))
                        Text("Checking…", style = MaterialTheme.typography.titleSmall)
                    } else {
                        Text("Try again", style = MaterialTheme.typography.titleSmall)
                    }
                }
                Spacer(Modifier.height(Space.sm))
            }
            Button(
                { signOut() },
                Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag(if (signInAgain) "invite.sign_in_again" else "invite.sign_out"),
                variant = if (signInAgain) ButtonVariant.Primary else ButtonVariant.Tonal,
                prefix = Lucide.LogOut,
            ) {
                Text(if (signInAgain) "Sign in again" else "Sign out", style = MaterialTheme.typography.titleSmall)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ContactLinks(discordUrl: String?) {
    val uri = LocalUriHandler.current
    fun open(url: String) {
        runCatching { uri.openUri(url) }
            .onFailure { showToast("Couldn't open the link", "No app on this phone can open it.", tone = ToastTone.Error) }
    }
    Row(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.extraLarge),
        horizontalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap),
    ) {
        if (discordUrl != null) {
            ContactLinkLogo(
                label = "Join Discord for invites",
                icon = DiscordIcon,
                badgeShape = MaterialShapes.Sunny.toShape(),
                tag = "invite.link.discord",
                pinned = true,
                modifier = Modifier.weight(1f),
                onClick = { open(discordUrl) },
            )
        }
        ContactLinkLogo(
            label = "Instagram, itsaster0",
            icon = Lucide.Instagram,
            badgeShape = MaterialShapes.Cookie7Sided.toShape(),
            tag = "invite.link.instagram",
            pinned = discordUrl == null,
            modifier = Modifier.weight(1f),
            onClick = { open(INSTAGRAM_URL) },
        )
        ContactLinkLogo(
            label = "Vitap Mate website",
            icon = Lucide.Globe,
            badgeShape = CircleShape,
            tag = "invite.link.website",
            modifier = Modifier.weight(1f),
            onClick = { open(WEBSITE_URL) },
        )
        ContactLinkLogo(
            label = "GitHub, source code",
            icon = Lucide.Github,
            badgeShape = MaterialShapes.Clover4Leaf.toShape(),
            tag = "invite.link.github",
            modifier = Modifier.weight(1f),
            onClick = { open(GITHUB_URL) },
        )
    }
}

@Composable
private fun ContactLinkLogo(
    label: String,
    icon: ImageVector,
    badgeShape: Shape,
    tag: String,
    pinned: Boolean = false,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    Box(
        modifier
            .height(56.dp)
            .clip(MaterialTheme.shapes.small)
            .background(AppTheme.colors.card)
            .tappable(onClick, label, Role.Button)
            .semantics { contentDescription = label }
            .testTag(tag),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(38.dp).background(if (pinned) scheme.primary else scheme.secondaryContainer, badgeShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, null, Modifier.size(18.dp), tint = if (pinned) scheme.onPrimary else scheme.onSecondaryContainer)
        }
        if (pinned) {
            ThemeBadge(
                BadgeRole.Avatar,
                tones.accentTone.subtle,
                Modifier.align(Alignment.TopEnd).padding(top = 6.dp, end = 6.dp).size(20.dp),
            ) {
                Icon(Lucide.Pin, null, Modifier.size(12.dp), tint = tones.accentTone.onSubtle)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun GateBadge(
    container: Color,
    content: Color,
    icon: ImageVector? = null,
    loading: Boolean = false,
) {
    Box(
        Modifier.padding(top = 18.dp, bottom = 24.dp).size(116.dp)
            .background(container, MaterialShapes.Cookie9Sided.toShape()),
        contentAlignment = Alignment.Center,
    ) {
        if (loading) {
            LoadingIndicator(Modifier.size(48.dp), color = content)
        } else if (icon != null) {
            Icon(icon, null, Modifier.size(48.dp), tint = content)
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun CheckingContent() {
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth().testTag("invite.checking")) {
        GateBadge(scheme.primaryContainer, scheme.onPrimaryContainer, loading = true)
        Text(
            "Checking access",
            style = MaterialTheme.typography.displaySmallEmphasized.copy(lineHeight = 1.06.em),
        )
        Text(
            "Just a moment while we check your account…",
            Modifier.padding(top = Space.md),
            style = MaterialTheme.typography.bodyLarge,
            color = scheme.onSurfaceVariant,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun NotInvitedContent(regno: String, message: String?, discordUrl: String?) {
    val scheme = MaterialTheme.colorScheme
    val cardColor = AppTheme.colors.card
    val context = LocalContext.current
    val haptics = rememberHaptics()
    Column(Modifier.fillMaxWidth().testTag("invite.not_invited")) {
        GateBadge(scheme.primaryContainer, scheme.onPrimaryContainer, icon = Lucide.Lock)
        Text(
            "Vitap Mate is invite-only",
            style = MaterialTheme.typography.displaySmallEmphasized.copy(lineHeight = 1.06.em),
        )
        Text(
            message ?: "Access is currently limited to invited students.",
            Modifier.padding(top = Space.md),
            style = MaterialTheme.typography.bodyLarge,
            color = scheme.onSurfaceVariant,
        )
        Spacer(Modifier.height(Space.xl))
        Row(
            Modifier.fillMaxWidth().clip(MaterialTheme.shapes.extraLarge).background(cardColor)
                .padding(horizontal = Space.lg, vertical = Space.md),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("Your registration number", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
                Text(
                    regno,
                    Modifier.padding(top = 2.dp).testTag("invite.regno"),
                    style = MaterialTheme.typography.titleLarge.copy(fontFamily = FontFamily.Monospace),
                    color = scheme.onSurface,
                )
            }
            IconAction(
                Lucide.Copy,
                {
                    if (context.copyText("Registration number", regno)) {
                        haptics.confirm()
                        showToast("Copied", regno)
                    }
                },
                "Copy registration number",
                Modifier.testTag("invite.copy_regno"),
                kind = IconActionKind.Plain,
            )
        }
        Spacer(Modifier.height(Space.md))
        Text(
            if (discordUrl != null) {
                "You can request an invite in Discord with your registration number. Once approved, this screen unlocks automatically."
            } else {
                "Only contact me if I've already given you access and it's still not working — include your registration number."
            },
            style = MaterialTheme.typography.bodyMedium,
            color = scheme.onSurfaceVariant,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun VerifyingContent(regno: String) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    Column(Modifier.fillMaxWidth().testTag("invite.verifying")) {
        GateBadge(tones.success.subtle, tones.success.base, loading = true)
        Text(
            "Verifying your account",
            style = MaterialTheme.typography.displaySmallEmphasized.copy(lineHeight = 1.06.em),
        )
        Text(
            "Confirming $regno. This only takes a few seconds.",
            Modifier.padding(top = Space.md),
            style = MaterialTheme.typography.bodyLarge,
            color = scheme.onSurfaceVariant,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FailedContent(regno: String?, message: String, kind: InviteFailureKind) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val offline = kind == InviteFailureKind.OFFLINE
    Column(Modifier.fillMaxWidth().testTag("invite.failed")) {
        GateBadge(
            tones.danger.subtle,
            tones.danger.base,
            icon = if (offline) Lucide.CloudOff else Lucide.TriangleAlert,
        )
        Text(
            when (kind) {
                InviteFailureKind.OFFLINE -> "No internet connection"
                InviteFailureKind.RETRY -> "Couldn't check your access"
                InviteFailureKind.SIGN_IN_AGAIN -> "Sign in again"
            },
            style = MaterialTheme.typography.displaySmallEmphasized.copy(lineHeight = 1.06.em),
        )
        Text(
            message,
            Modifier.padding(top = Space.md),
            style = MaterialTheme.typography.bodyLarge,
            color = scheme.onSurfaceVariant,
        )
        if (regno != null) {
            Spacer(Modifier.height(Space.lg))
            Row(
                Modifier.fillMaxWidth().clip(MaterialTheme.shapes.large).background(scheme.surfaceContainerHighest)
                    .padding(Space.md),
                horizontalArrangement = Arrangement.spacedBy(Space.sm),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Lucide.Info, null, Modifier.size(18.dp), tint = scheme.onSurfaceVariant)
                Text(
                    "Signed in as $regno",
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                    textAlign = TextAlign.Start,
                )
            }
        }
    }
}
