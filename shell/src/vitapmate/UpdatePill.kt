package vitapmate

import androidx.compose.animation.*
import androidx.compose.foundation.background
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
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.X
import vitapmate.ui.AppTheme
import vitapmate.ui.BottomDockState
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.NavBarSpace
import vitapmate.ui.ProgressBar
import vitapmate.ui.Space
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.system.SurfaceRole

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun UpdatePillHost(
    overridePill: UpdatePill? = null,
    onOverrideStart: (() -> Unit)? = null,
    onOverrideClick: (() -> Unit)? = null,
    overrideDismissible: Boolean = true,
    isForcedOffline: Boolean = false,
) {
    val host = LocalHostAppActions.current
    val activePill = overridePill ?: host.updatePill
    val bar by remember { derivedStateOf { NavBarSpace.px > 0 } }
    // One thing in the dock at a time: the OTP pill and toasts win, and a screen already showing
    // its own update button keeps the pill away (except offline-forced, the only way back).
    val canShow = activePill != null && bar && !BottomDockState.otpVisible && !BottomDockState.toastVisible &&
        (isForcedOffline || !BottomDockState.screenOffersUpdate)
    val insets = WindowInsets.navigationBars
    val motion = MaterialTheme.motionScheme
    AnimatedContent(
        activePill.takeIf { canShow },
        Modifier.fillMaxSize().wrapContentSize(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = Space.lg).offset {
            val rest = insets.getBottom(this) + Space.lg.roundToPx()
            IntOffset(0, -(NavBarSpace.px + Space.md.roundToPx() - rest).coerceAtLeast(0))
        },
        transitionSpec = { (scaleIn(motion.fastSpatialSpec(), 0.9f) + fadeIn()) togetherWith (scaleOut(targetScale = 0.9f) + fadeOut()) using SizeTransform(clip = false) },
        contentAlignment = Alignment.BottomCenter,
        contentKey = { it?.let { p -> p::class to isForcedOffline } },
        label = "update",
    ) { p ->
        if (p != null) {
            Pill(
                p = p,
                onStart = if (overridePill != null && onOverrideStart != null) onOverrideStart else host::startUpdate,
                onPillClick = if (overridePill != null) onOverrideClick else null,
                dismissible = if (overridePill != null) overrideDismissible else p !is UpdatePill.Downloading,
                forced = isForcedOffline,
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
    forced: Boolean,
) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val design = AppTheme.design
    val host = LocalHostAppActions.current
    // Offline-forced reads as a neutral outlined state, never as a soft "new version" nudge.
    val tone = when {
        forced -> neutralTone
        p == UpdatePill.Ready -> tones.success
        else -> tones.accentTone
    }
    design.surface.Container(
        role = SurfaceRole.Toast,
        modifier = Modifier.padding(horizontal = Space.page).widthIn(max = 560.dp).fillMaxWidth().testTag("update.pill"),
        shape = design.surface.containerShape(SurfaceRole.Toast, design.shapes.pill),
        fill = if (forced) scheme.surface else scheme.surfaceContainerHigh,
        borderColor = if (forced) scheme.outlineVariant else null,
        onClick = if (forced) onPillClick ?: onStart else onPillClick,
        padding = PaddingValues(start = 8.dp, end = if (dismissible) 4.dp else 8.dp, top = 4.dp, bottom = 4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(36.dp).background(tone.subtle, CircleShape), Alignment.Center) {
                val icon = when {
                    forced -> Lucide.TriangleAlert
                    p == UpdatePill.Ready -> Lucide.Check
                    else -> Lucide.Download
                }
                Icon(icon, null, Modifier.size(17.dp), tint = tone.onSubtle)
            }
            Column(Modifier.weight(1f).padding(horizontal = 10.dp)) {
                val title = when {
                    forced -> "Update required"
                    p == UpdatePill.Available -> "Update available"
                    p is UpdatePill.Downloading -> "Downloading update"
                    p == UpdatePill.Ready -> "Update ready"
                    p is UpdatePill.RemoteAvailable -> p.version?.takeIf { it.isNotBlank() }?.let { "v$it available" } ?: "Update available"
                    else -> "Update available"
                }
                Text(title, style = MaterialTheme.typography.labelLargeEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
                when {
                    forced -> Subtitle("Offline mode · tap to update")
                    p is UpdatePill.Downloading -> ProgressBar(p.fraction, tones.accent, Modifier.padding(top = 5.dp), height = 4.dp)
                    p == UpdatePill.Ready -> Subtitle("Restart to use the new version.")
                    p is UpdatePill.RemoteAvailable -> p.note?.takeIf { it.isNotBlank() }?.let { Subtitle(it) }
                }
            }
            val action = Modifier.minimumInteractiveComponentSize()
            when (p) {
                is UpdatePill.Downloading -> Text(
                    "${(p.fraction * 100).toInt()}%",
                    Modifier.padding(horizontal = 12.dp).testTag("update.progress"),
                    style = MaterialTheme.typography.labelMedium.nums(),
                    color = scheme.onSurfaceVariant,
                )
                UpdatePill.Available -> Button(onStart, action.testTag("update.start"), size = ButtonSize.Sm) { Text("Update") }
                UpdatePill.Ready -> Button(host::completeUpdate, action.testTag("update.restart"), size = ButtonSize.Sm) { Text("Restart") }
                is UpdatePill.RemoteAvailable -> Button(onStart, action.testTag("update.start"), size = ButtonSize.Sm) {
                    Text(if (p.isSideload) "Get APK" else "Update", maxLines = 1)
                }
            }
            if (dismissible) {
                IconButton(host::dismissUpdate, Modifier.size(48.dp).testTag("update.close")) {
                    Icon(Lucide.X, "Close", Modifier.size(16.dp), tint = scheme.onSurfaceVariant)
                }
            }
        }
    }
}

@Composable
private fun Subtitle(text: String) {
    Text(text, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
}
