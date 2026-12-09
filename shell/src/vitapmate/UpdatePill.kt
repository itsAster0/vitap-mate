package vitapmate

import androidx.compose.animation.*
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.X
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.NavBarSpace
import vitapmate.ui.ProgressBar
import vitapmate.ui.Space
import vitapmate.ui.nums

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun UpdatePillHost(
    overridePill: UpdatePill? = null,
    onOverrideStart: (() -> Unit)? = null,
    onOverrideClick: (() -> Unit)? = null,
    overrideDismissible: Boolean = true,
) {
    val host = LocalHostAppActions.current
    val activePill = overridePill ?: host.updatePill
    val bar by remember { derivedStateOf { NavBarSpace.px > 0 } }
    val insets = WindowInsets.navigationBars
    val motion = MaterialTheme.motionScheme
    AnimatedContent(
        activePill.takeIf { bar },
        Modifier.fillMaxSize().wrapContentSize(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = Space.lg).offset {
            val rest = insets.getBottom(this) + Space.lg.roundToPx()
            IntOffset(0, -(NavBarSpace.px + Space.md.roundToPx() - rest).coerceAtLeast(0))
        },
        transitionSpec = { (scaleIn(motion.fastSpatialSpec(), 0.9f) + fadeIn()) togetherWith (scaleOut(targetScale = 0.9f) + fadeOut()) using SizeTransform(clip = false) },
        contentAlignment = Alignment.BottomCenter,
        contentKey = { it?.let { p -> p::class } },
        label = "update",
    ) { p ->
        if (p != null) {
            Pill(
                p = p,
                onStart = if (overridePill != null && onOverrideStart != null) onOverrideStart else host::startUpdate,
                onPillClick = if (overridePill != null) onOverrideClick else null,
                dismissible = if (overridePill != null) overrideDismissible else p !is UpdatePill.Downloading,
            )
        }
    }
}

@Composable
private fun Pill(
    p: UpdatePill,
    onStart: () -> Unit,
    onPillClick: (() -> Unit)?,
    dismissible: Boolean,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val host = LocalHostAppActions.current
    val tone = if (p == UpdatePill.Ready) tones.success else tones.accentTone
    Surface(
        Modifier.padding(horizontal = Space.page).widthIn(max = 560.dp).fillMaxWidth().testTag("update.pill"),
        shape = CircleShape,
        color = scheme.surfaceContainerHigh,
        shadowElevation = 6.dp,
    ) {
        Row(
            Modifier
                .then(if (onPillClick != null) Modifier.clickable(onClick = onPillClick) else Modifier)
                .padding(start = 8.dp, end = if (dismissible) 6.dp else 10.dp, top = 6.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(34.dp).background(tone.subtle, CircleShape), Alignment.Center) {
                Icon(if (p == UpdatePill.Ready) Lucide.Check else Lucide.Download, null, Modifier.size(17.dp), tint = tone.onSubtle)
            }
            Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
                val title = when (p) {
                    UpdatePill.Available -> "Update available"
                    is UpdatePill.Downloading -> "Downloading update"
                    UpdatePill.Ready -> "Update ready"
                    is UpdatePill.RemoteAvailable -> p.version?.takeIf { it.isNotBlank() }?.let { "v$it available" } ?: "Update available"
                }
                Text(title, style = MaterialTheme.typography.labelLargeEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
                when (p) {
                    is UpdatePill.Downloading -> ProgressBar(p.fraction, tones.accent, Modifier.padding(top = 5.dp), height = 4.dp)
                    UpdatePill.Ready -> Text("Restart to use the new version.", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
                    is UpdatePill.RemoteAvailable -> p.note?.takeIf { it.isNotBlank() }?.let { note ->
                        Text(
                            note,
                            style = MaterialTheme.typography.labelMedium,
                            color = scheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    UpdatePill.Available -> {}
                }
            }
            when (p) {
                is UpdatePill.Downloading -> Text(
                    "${(p.fraction * 100).toInt()}%",
                    Modifier.padding(horizontal = 12.dp).testTag("update.progress"),
                    style = MaterialTheme.typography.labelMedium.nums(),
                    color = scheme.onSurfaceVariant,
                )
                UpdatePill.Available -> Button(onStart, Modifier.testTag("update.start"), size = ButtonSize.Sm) { Text("Update") }
                UpdatePill.Ready -> Button(host::completeUpdate, Modifier.testTag("update.restart"), size = ButtonSize.Sm) { Text("Restart") }
                is UpdatePill.RemoteAvailable -> Button(onStart, Modifier.testTag("update.start"), size = ButtonSize.Sm) {
                    Text(if (p.isSideload) "Get APK" else "Update")
                }
            }
            if (dismissible) {
                IconButton(host::dismissUpdate, Modifier.size(40.dp).testTag("update.close")) {
                    Icon(Lucide.X, "Close", Modifier.size(16.dp), tint = scheme.onSurfaceVariant)
                }
            }
        }
    }
}
