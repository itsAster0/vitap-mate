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
import androidx.compose.material3.IconButton as M3IconButton
import androidx.compose.material3.Surface

/**
 * The last refresh failed but cached data is shown: a tinted banner with what happened, "Try
 * again" (or "Sign in again"), "Details" (Inspector at the flow) and a close button.
 */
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
    Surface(modifier.fillMaxWidth().testTag("problem.banner"), MaterialTheme.shapes.large, tone.subtle, tone.onSubtle) {
        Row(Modifier.padding(start = Space.lg, top = Space.md), verticalAlignment = Alignment.Top) {
            Icon(icon, null, Modifier.padding(top = 2.dp).size(20.dp), tint = tone.base)
            Spacer(Modifier.width(Space.md))
            Column(Modifier.weight(1f)) {
                Text(problem.title, style = MaterialTheme.typography.titleSmallEmphasized)
                Text(problem.message, style = MaterialTheme.typography.bodyMedium, maxLines = 3, overflow = TextOverflow.Ellipsis)
                // Text buttons pad 12 dp; pull them left so their labels line up with the message.
                Row(Modifier.offset(x = (-12).dp).padding(vertical = Space.xs), verticalAlignment = Alignment.CenterVertically) {
                    val pad = ButtonDefaults.TextButtonContentPadding
                    action?.let {
                        TextButton(it, Modifier.testTag("problem.action"), contentPadding = pad) {
                            Text(if (signIn == null) "Try again" else if (AppStore.view.account.rejected) "Update password" else "Sign in again", color = tone.onSubtle)
                        }
                    }
                    TextButton({ inspector.open(problem.flow) }, Modifier.testTag("problem.details"), contentPadding = pad) {
                        Text("Details", color = tone.onSubtle.copy(alpha = 0.8f))
                    }
                }
            }
            M3IconButton(onDismiss, Modifier.testTag("problem.dismiss")) { Icon(Lucide.X, "Dismiss", Modifier.size(18.dp)) }
        }
    }
}
