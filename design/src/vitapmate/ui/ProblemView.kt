package vitapmate.ui

import androidx.compose.foundation.background
import vitapmate.data.AppStore
import vitapmate.data.rejected
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.LogIn
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RotateCw
import vitapmate.data.LocalInspector
import vitapmate.data.Problem
import vitapmate.data.ProblemKind
import androidx.compose.material3.Button as M3Button

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ProblemView(
    problem: Problem,
    onRetry: (() -> Unit)?,
    modifier: Modifier = Modifier,
    onSignIn: (() -> Unit)? = LocalSignIn.current,
    busy: Boolean = false,
) {
    val (icon, tone) = problem.kind.look()
    val inspector = LocalInspector.current
    val signIn = problem.kind == ProblemKind.SIGN_IN_NEEDED && onSignIn != null
    val inviteRequired = problem.kind == ProblemKind.INVITE_REQUIRED
    Column(
        modifier.padding(horizontal = Space.xl, vertical = Space.xxl).widthIn(max = 420.dp).testTag("problem.view"),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(88.dp).background(tone.subtle, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
            Icon(icon, null, Modifier.size(36.dp), tint = tone.base)
        }
        Spacer(Modifier.height(Space.xl))
        Text(problem.title, style = MaterialTheme.typography.headlineSmallEmphasized, textAlign = TextAlign.Center)
        Spacer(Modifier.height(Space.sm))
        Text(
            problem.message,
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        if (inviteRequired) {
            Spacer(Modifier.height(Space.lg))
            InviteRequiredActions()
        }
        Spacer(Modifier.height(Space.xl))
        val action = if (signIn) onSignIn else onRetry?.takeIf { problem.retryable }
        if (action != null) {
            M3Button(action, modifier = Modifier.testTag("problem.action"), enabled = !busy, shapes = ButtonDefaults.shapes()) {
                if (busy) LoadingIndicator(Modifier.size(ButtonDefaults.IconSize))
                else Icon(if (signIn) Lucide.LogIn else Lucide.RotateCw, null, Modifier.size(ButtonDefaults.IconSize))
                Spacer(Modifier.size(ButtonDefaults.IconSpacing))
                Text(if (!signIn) "Try again" else if (AppStore.view.account.rejected) "Update password" else "Sign in again")
            }
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(0.dp)) {
            TextButton({ inspector.open(problem.flow) }, Modifier.padding(top = Space.sm).testTag("problem.details")) { Text("Details") }
            Text(
                problem.flow,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f),
            )
        }
    }
}

@Composable
private fun InviteRequiredActions() {
    val regno = rememberInviteRegno()
    val discordUrl = safeDiscordUrl(AppStore.view.discordUrl)
    Column(
        Modifier.fillMaxWidth().testTag("problem.invite_required"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Space.md),
    ) {
        if (regno != null) {
            InviteRegnoCard(regno)
        }
        ContactLinks(discordUrl)
    }
}
