package vitapmate.features.login

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.*
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import vitapmate.core.Forwarding
import vitapmate.ui.AppSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ButtonVariant
import vitapmate.ui.Space
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.ui.unit.dp

internal data class CleanupTarget(val sender: String, val address: String, val account: String?)

internal fun Forwarding?.cleanupTarget(): CleanupTarget? = when (this) {
    is Forwarding.Waiting -> CleanupTarget(sender, address, collegeMail)
    is Forwarding.On -> CleanupTarget(sender, address, collegeMail)
    is Forwarding.Off, null -> null
}

@Composable
internal fun GmailCleanup(sender: String, address: String, account: String? = null) {
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxWidth().clip(MaterialTheme.shapes.extraLarge).background(scheme.surfaceContainerHigh).padding(Space.lg).testTag("forwarding.cleanup"),
        verticalArrangement = Arrangement.spacedBy(Space.md),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(Space.xs)) {
            Text("Clean up Gmail", style = MaterialTheme.typography.titleSmall, color = scheme.onSurface)
            Text("On a phone, first turn on Chrome ⋮ → Desktop site.", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        }
        CleanupStep(
            number = 1,
            title = "Delete the filter",
            body = "Filters → the one for $sender → Delete",
            linkLabel = "Open filters",
            url = gmailUrl(GmailPage.Filters, account),
        )
        CleanupStep(
            number = 2,
            title = "Remove the address",
            body = "Forwarding → pick $address → Remove address",
            linkLabel = "Open forwarding",
            url = gmailUrl(GmailPage.Forwarding, account),
            last = true,
        )
    }
}

@Composable
private fun CleanupStep(number: Int, title: String, body: String, linkLabel: String, url: String, last: Boolean = false) {
    val scheme = MaterialTheme.colorScheme
    val openInBrowser = rememberBrowserOpener()
    val rail = scheme.surfaceContainerHighest
    Row(
        horizontalArrangement = Arrangement.spacedBy(Space.md),
        modifier = Modifier.testTag("forwarding.cleanup.step$number").drawBehind {
            if (!last) {
                val x = 15.dp.toPx()
                drawLine(rail, Offset(x, 32.dp.toPx()), Offset(x, size.height + Space.md.toPx()), 2.dp.toPx())
            }
        },
    ) {
        Box(Modifier.size(30.dp).background(scheme.secondaryContainer, CircleShape), Alignment.Center) {
            Text("$number", style = MaterialTheme.typography.labelLarge, color = scheme.onSecondaryContainer)
        }
        Column(Modifier.weight(1f).padding(top = 4.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall, color = scheme.onSurface)
            Text(body, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
            Button(
                { openInBrowser(url) },
                Modifier.testTag("forwarding.cleanup.step$number.link"),
                variant = ButtonVariant.Ghost,
                size = ButtonSize.Sm,
                prefix = Lucide.ExternalLink,
            ) {
                Text(linkLabel, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
internal fun ForwardingConfirmSheet(
    onDismiss: () -> Unit,
    icon: ImageVector,
    title: String,
    body: String,
    confirmLabel: String,
    confirmTag: String,
    dismissTag: String,
    sheetTag: String,
    target: CleanupTarget?,
    onConfirm: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    AppSheet(onDismiss, sheetTag) {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = Space.xl).padding(bottom = Space.xl),
            verticalArrangement = Arrangement.spacedBy(Space.md),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(Modifier.size(60.dp).background(tones.danger.subtle, MaterialShapes.Sunny.toShape()), Alignment.Center) {
                Icon(icon, null, Modifier.size(26.dp), tint = tones.danger.base)
            }
            Text(
                title,
                Modifier.fillMaxWidth().semantics { heading() },
                style = MaterialTheme.typography.headlineSmall,
                color = scheme.onSurface,
                textAlign = TextAlign.Center,
            )
            Text(
                body,
                Modifier.fillMaxWidth(),
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            target?.let { GmailCleanup(it.sender, it.address, it.account) }
            Row(Modifier.fillMaxWidth().padding(top = Space.xs), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val side = Modifier.weight(1f).heightIn(min = 48.dp)
                Button(
                    onDismiss,
                    side.testTag(dismissTag),
                    variant = ButtonVariant.Tonal,
                ) { Text("Cancel", maxLines = 1, overflow = TextOverflow.Ellipsis) }
                Button(
                    onConfirm,
                    side.testTag(confirmTag),
                    variant = ButtonVariant.Danger,
                ) { Text(confirmLabel, maxLines = 1, overflow = TextOverflow.Ellipsis) }
            }
        }
    }
}
