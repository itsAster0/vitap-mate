package vitapmate.ui

import androidx.compose.foundation.layout.*
import vitapmate.data.AppStore
import vitapmate.data.rejected
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.X
import vitapmate.data.LocalInspector
import vitapmate.data.Problem
import vitapmate.data.ProblemKind
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.SurfaceRole
import androidx.compose.material3.IconButton as M3IconButton

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ProblemBanner(
    problem: Problem,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    onRetry: (() -> Unit)? = null,
    onSignIn: (() -> Unit)? = LocalSignIn.current,
) {
    val (icon, tone) = problem.kind.look()
    val inspector = LocalInspector.current
    val signIn = onSignIn.takeIf { problem.kind == ProblemKind.SIGN_IN_NEEDED }
    val action = signIn ?: onRetry?.takeIf { problem.retryable }
    val design = AppTheme.design
    // Same frame as the notice and paused strips: 28 dp card, 40 dp status badge.
    design.surface.Container(
        role = SurfaceRole.Card,
        modifier = modifier.fillMaxWidth().testTag("problem.banner"),
        shape = design.surface.containerShape(SurfaceRole.Card, design.shapes.extraLargeIncreased),
        fill = tone.subtle,
        borderColor = null,
        onClick = null,
        padding = PaddingValues(start = Space.sm, top = Space.sm),
    ) {
        Row(verticalAlignment = Alignment.Top) {
            design.surface.Badge(BadgeRole.Status, tone.base, Modifier.size(40.dp), variant = problem.kind.badgeVariant) {
                Icon(icon, null, Modifier.size(20.dp), tint = tone.subtle)
            }
            Spacer(Modifier.width(Space.md))
            Column(Modifier.weight(1f).padding(top = 2.dp)) {
                Text(problem.title, style = MaterialTheme.typography.titleSmallEmphasized, color = tone.onSubtle)
                Text(problem.message, style = MaterialTheme.typography.bodyMedium, color = tone.onSubtle, maxLines = 3, overflow = TextOverflow.Ellipsis)
                // Text buttons pad 12 dp; pull them left so their labels line up with the message.
                Row(Modifier.offset(x = (-12).dp).padding(vertical = Space.xs), verticalAlignment = Alignment.CenterVertically) {
                    val pad = ButtonDefaults.TextButtonContentPadding
                    action?.let {
                        TextButton(it, Modifier.testTag("problem.action"), contentPadding = pad) {
                            Text(if (signIn == null) "Try again" else if (AppStore.view.account.rejected) "Update password" else "Sign in again", color = tone.onSubtle)
                        }
                    }
                    TextButton({ inspector.open(problem.flow) }, Modifier.testTag("problem.details"), contentPadding = pad) {
                        Text("Details", color = tone.onSubtle)
                    }
                }
            }
            M3IconButton(onDismiss, Modifier.testTag("problem.dismiss")) { Icon(Lucide.X, "Dismiss", Modifier.size(18.dp), tint = tone.onSubtle) }
        }
    }
}
