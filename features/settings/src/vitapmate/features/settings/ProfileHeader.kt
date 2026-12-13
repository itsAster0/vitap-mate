package vitapmate.features.settings

import androidx.compose.foundation.background
import vitapmate.data.AppStore
import vitapmate.data.rejected
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.CloudOff
import com.composables.icons.lucide.Lucide
import vitapmate.data.Activity
import vitapmate.data.OtpPrompt
import vitapmate.data.SemesterChoice
import vitapmate.ui.AppTheme
import vitapmate.ui.Avatar
import vitapmate.ui.AvatarMenu
import vitapmate.ui.CameraBadge
import vitapmate.ui.LocalNav
import vitapmate.ui.Route
import vitapmate.ui.heroCookie
import vitapmate.ui.StatusChip
import vitapmate.ui.shortSemesterName
import vitapmate.ui.tappable

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ProfileHeader(user: String?, name: String?, vtopPhoto: String?, regno: String?, modifier: Modifier = Modifier) {
    val nav = LocalNav.current
    var menu by remember { mutableStateOf(false) }
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val semester = SemesterChoice.semesters?.let { list -> list.items.firstOrNull { it.id == list.selected } }
    val offline = Activity.offline
    val rejected = AppStore.view.account.rejected
    val number = regno?.takeIf { it.isNotBlank() && !it.equals(user, ignoreCase = true) }
    val otp by OtpPrompt.challenge.collectAsState()
    val showOffline = user != null && !rejected && otp == null && offline
    val (state, tone) = when {
        user == null -> "Not signed in" to tones.warning
        rejected -> "Needs attention" to tones.warning
        otp != null -> "OTP waiting" to tones.danger
        showOffline -> "Offline" to tones.warning
        else -> "Signed in" to tones.success
    }
    Box(
        modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)
            .clip(MaterialTheme.shapes.extraLarge).background(tones.accentTone.subtle).heroCookie()
            .tappable({ nav.push(Route.Screen("profile")) }, "Open profile and mentor", Role.Button)
            .testTag("settings.user")
            .semantics(mergeDescendants = true) {
                contentDescription = listOfNotNull(name, user, number, semester?.let(::shortSemesterName), state, "Open profile and mentor").joinToString(", ")
            },
    ) {
        Row(Modifier.fillMaxWidth().padding(start = 18.dp, top = 18.dp, end = 14.dp, bottom = 18.dp), horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Box {
                Avatar(
                    (name ?: user)?.firstOrNull()?.uppercase().orEmpty(),
                    78.dp,
                    Modifier.tappable({ menu = true }, "Profile photo", Role.Button).testTag("settings.avatar"),
                    shape = MaterialShapes.Cookie9Sided.toShape(),
                    style = MaterialTheme.typography.headlineMediumEmphasized,
                )
                CameraBadge(28.dp, Modifier.align(Alignment.BottomEnd).offset(4.dp, 2.dp))
                AvatarMenu(menu, { menu = false }, vtopPhoto)
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(name ?: user ?: "…", style = MaterialTheme.typography.titleLargeEmphasized, color = scheme.onSurface, maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (name != null && user != null) {
                    Text(user, style = MaterialTheme.typography.labelLarge, color = tones.accentTone.onSubtle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                listOfNotNull(number, semester?.let(::shortSemesterName)).takeIf { it.isNotEmpty() }?.let {
                    Text(it.joinToString(" · "), style = MaterialTheme.typography.bodyMedium, color = tones.accentTone.onSubtle, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (showOffline) {
                    Box(Modifier.padding(top = 6.dp).background(tone.subtle, MaterialTheme.shapes.small).padding(horizontal = 8.dp, vertical = 3.dp).testTag("settings.offline")) {
                        Icon(Lucide.CloudOff, null, Modifier.size(16.dp), tint = tone.base)
                    }
                } else {
                    StatusChip(state, tone, Modifier.padding(top = 6.dp))
                }
            }
            Icon(Lucide.ChevronRight, null, Modifier.size(20.dp), tint = tones.accentTone.onSubtle)
        }
    }
}
