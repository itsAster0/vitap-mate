package vitapmate.ui

import androidx.compose.foundation.background
import vitapmate.data.AppStore
import vitapmate.data.rejected
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.LogIn
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RotateCw
import com.composables.icons.lucide.Wrench
import vitapmate.core.StatusFixAction
import vitapmate.data.LocalInspector
import vitapmate.data.Problem
import vitapmate.data.ProblemKind

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ProblemView(
    problem: Problem,
    onRetry: (() -> Unit)?,
    modifier: Modifier = Modifier,
    onSignIn: (() -> Unit)? = LocalSignIn.current,
    busy: Boolean = false,
) {
    if (problem.kind == ProblemKind.FEATURE_PAUSED) {
        PausedView(problem, onRetry, modifier, busy)
        return
    }
    val (icon, tone) = problem.kind.look()
    val inspector = LocalInspector.current
    val signIn = problem.kind == ProblemKind.SIGN_IN_NEEDED && onSignIn != null
    val inviteRequired = problem.kind == ProblemKind.INVITE_REQUIRED
    ProblemFrame(MaterialShapes.Cookie9Sided.toShape(), icon, tone, problem.title, problem.message, modifier) {
        if (inviteRequired) {
            Spacer(Modifier.height(Space.lg))
            InviteRequiredActions()
        }
        Spacer(Modifier.height(Space.xl))
        val action = if (signIn) onSignIn else onRetry?.takeIf { problem.retryable }
        if (action != null) {
            Button(
                action.takeIf { !busy },
                Modifier.testTag("problem.action"),
                prefix = (if (signIn) Lucide.LogIn else Lucide.RotateCw).takeIf { !busy },
            ) {
                if (busy) LoadingIndicator(Modifier.size(ButtonDefaults.IconSize))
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

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ProblemFrame(
    badge: Shape,
    icon: ImageVector,
    tone: Tone,
    title: String,
    message: String,
    modifier: Modifier,
    below: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier.padding(horizontal = Space.xl, vertical = Space.xxl).widthIn(max = 420.dp).testTag("problem.view"),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.size(88.dp).background(tone.subtle, badge), Alignment.Center) {
            Icon(icon, null, Modifier.size(36.dp), tint = tone.base)
        }
        Spacer(Modifier.height(Space.xl))
        Text(title, style = MaterialTheme.typography.headlineSmallEmphasized, textAlign = TextAlign.Center)
        Spacer(Modifier.height(Space.sm))
        Text(
            message,
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        below()
    }
}

/**
 * A page or action the server paused on this version: one way forward (Update, else Check again),
 * the note when there is one, and no debug ids; this is expected, not a failure.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun PausedView(problem: Problem, onRetry: (() -> Unit)?, modifier: Modifier, busy: Boolean) {
    val config = AppStore.view.clientConfig
    val routeId = (LocalRoute.current as? Route.Screen)?.id
    val paused = problem.scope?.let(config::pausedFor) ?: routeId?.let(config::pausedForRoute)
    val fix = paused?.fixAction
    val isUpdate = fix is StatusFixAction.Update
    val tone = statusTone(fix)
    val notice = paused?.noticeId?.let(config::noticeById)
    val openUpdate = LocalOpenUpdateUrl.current
    val openNotice = LocalOpenNotice.current
    val check = rememberConfigCheck(paused?.scope ?: problem.scope, onCleared = onRetry)
    TrackScreenUpdateOffer("problem.paused", isUpdate && openUpdate != null)
    ProblemFrame(
        (if (isUpdate) MaterialShapes.Cookie9Sided else MaterialShapes.Sunny).toShape(),
        if (isUpdate) Lucide.Download else Lucide.Wrench,
        tone,
        paused?.title ?: problem.title,
        paused?.message ?: problem.message,
        modifier,
    ) {
        paused?.etaDetail?.let {
            Spacer(Modifier.height(Space.lg))
            Row(
                Modifier.background(tone.subtle, AppTheme.shapes.pill).padding(horizontal = Space.md, vertical = Space.sm),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Space.sm),
            ) {
                Icon(Lucide.Clock, null, Modifier.size(16.dp), tint = tone.base)
                Text(it, style = MaterialTheme.typography.labelLarge, color = tone.onSubtle)
            }
        }
        Spacer(Modifier.height(Space.xl))
        if (fix is StatusFixAction.Update && openUpdate != null) {
            Button({ openUpdate(fix.url) }, Modifier.testTag("problem.update"), prefix = Lucide.Download) {
                Text(fix.label.ifBlank { config.updateButtonLabel.ifBlank { "Update" } })
            }
        } else {
            val checking = check.state == ConfigCheckState.Checking || busy
            Button(
                check.check.takeIf { !checking },
                Modifier.testTag("problem.check"),
                prefix = Lucide.RotateCw.takeIf { !checking },
            ) {
                if (checking) LoadingIndicator(Modifier.size(ButtonDefaults.IconSize))
                Text(if (checking) "Checking…" else "Check again")
            }
            if (check.state == ConfigCheckState.StillPaused) {
                Text(
                    "Still paused · checked just now",
                    Modifier.padding(top = Space.sm).testTag("problem.check.result"),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (notice != null && openNotice != null) {
            Button({ openNotice(notice) }, Modifier.padding(top = Space.xs).testTag("problem.note"), variant = ButtonVariant.Ghost, size = ButtonSize.Sm) {
                Text("Read note")
            }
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
