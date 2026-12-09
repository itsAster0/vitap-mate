package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import vitapmate.core.Core
import vitapmate.data.AppStore
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.data.username
import vitapmate.platform.Platform
import vitapmate.ui.system.IconActionKind

@Composable
fun rememberInviteRegno(): String? {
    val fallbackUser = AppStore.view.account.username
    val regno by produceState(fallbackUser, fallbackUser) {
        val saved = orNull { coreFlow("invite.regno", Core::savedAccount) }
        value = saved?.registrationNumber?.takeIf { it.isNotBlank() } ?: saved?.username ?: fallbackUser
    }
    return regno?.takeIf { it.isNotBlank() }
}

@Composable
fun InviteRegnoCard(regno: String, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val haptics = rememberHaptics()
    Row(
        modifier.fillMaxWidth().clip(MaterialTheme.shapes.extraLarge).background(AppTheme.colors.card)
            .padding(horizontal = Space.lg, vertical = Space.md),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("Your registration number", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
            Text(
                regno,
                Modifier.padding(top = 2.dp).testTag("problem.invite_regno"),
                style = MaterialTheme.typography.titleMedium.copy(fontFamily = FontFamily.Monospace),
                color = scheme.onSurface,
            )
        }
        IconAction(
            Lucide.Copy,
            {
                if (Platform.actions.copyText("Registration number", regno)) {
                    haptics.confirm()
                    showToast("Copied", regno)
                }
            },
            "Copy registration number",
            Modifier.testTag("problem.invite_copy_regno"),
            kind = IconActionKind.Plain,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun InviteOnlyView(
    modifier: Modifier = Modifier,
    title: String = "This feature is invite-only",
    message: String? = null,
    fillHeight: Boolean = false,
) {
    val scheme = MaterialTheme.colorScheme
    val discordUrl = safeDiscordUrl(AppStore.view.discordUrl)
    val resolvedMessage = message?.takeIf { it.isNotBlank() }
        ?: AppStore.view.inviteMessage?.takeIf { it.isNotBlank() }
        ?: "Access is currently limited to invited students."
    val regno = rememberInviteRegno()

    Column(
        modifier.widthIn(max = 460.dp).fillMaxWidth().testTag("invite.feature_only"),
        verticalArrangement = Arrangement.spacedBy(Space.md),
    ) {
        Column(
            Modifier
                .then(if (fillHeight) Modifier.weight(1f).verticalScroll(rememberScrollState()) else Modifier)
                .fillMaxWidth(),
        ) {
            Box(
                Modifier.padding(top = Space.sm, bottom = Space.lg).size(88.dp)
                    .background(scheme.primaryContainer, MaterialShapes.Cookie9Sided.toShape()),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Lucide.Lock, null, Modifier.size(36.dp), tint = scheme.onPrimaryContainer)
            }
            Text(
                title,
                style = MaterialTheme.typography.headlineSmallEmphasized.copy(lineHeight = 1.1.em),
            )
            Text(
                resolvedMessage,
                Modifier.padding(top = Space.sm),
                style = MaterialTheme.typography.bodyLarge,
                color = scheme.onSurfaceVariant,
            )
            if (regno != null) {
                Spacer(Modifier.height(Space.xl))
                InviteRegnoCard(regno)
            }
            Spacer(Modifier.height(Space.md))
            Text(
                if (discordUrl != null) {
                    "You can request an invite in Discord with your registration number. Once approved, this unlocks automatically."
                } else {
                    "Only contact me if I've already given you access and it's still not working — include your registration number."
                },
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
            )
        }
        ContactLinks(discordUrl, Modifier.padding(top = Space.md))
    }
}
