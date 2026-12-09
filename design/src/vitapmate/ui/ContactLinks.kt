package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Github
import com.composables.icons.lucide.Globe
import com.composables.icons.lucide.Instagram
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Pin
import vitapmate.ui.system.BadgeRole

private const val INSTAGRAM_URL = "https://www.instagram.com/itsaster0/"
private const val WEBSITE_URL = "https://aster0.dev/vitapmate"
private const val GITHUB_URL = "https://github.com/itsAster0/vitap-mate"

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ContactLinks(discordUrl: String?, modifier: Modifier = Modifier) {
    val uri = LocalUriHandler.current
    fun open(url: String) {
        runCatching { uri.openUri(url) }
            .onFailure { showToast("Couldn't open the link", "No app on this phone can open it.", tone = ToastTone.Error) }
    }
    Row(
        modifier.fillMaxWidth().clip(MaterialTheme.shapes.extraLarge).testTag("invite.links"),
        horizontalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap),
    ) {
        if (discordUrl != null) {
            ContactLinkLogo(
                label = "Vitap Mate Discord",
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
