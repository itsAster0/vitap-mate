package vitapmate

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.ArrowUp
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.core.ClientConfigView
import vitapmate.core.ClientNotice
import vitapmate.core.ClientUpdateInfo
import vitapmate.core.InstallChannel
import vitapmate.data.AppStore
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.Space
import vitapmate.ui.nums
import vitapmate.ui.system.SurfaceRole

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun UpdateRequired(
    remoteUpdate: ClientUpdateInfo? = null,
    config: ClientConfigView = AppStore.view.clientConfig,
    canBrowseOffline: Boolean = false,
    onBrowseOffline: (() -> Unit)? = null,
    onReadNote: (() -> Unit)? = null,
    linkedNotice: ClientNotice? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val design = AppTheme.design
    val host = LocalHostAppActions.current
    val scope = rememberCoroutineScope()
    val versionPill = versionPill(
        currentVersion = config.appVersion,
        currentBuild = config.appBuild.takeIf { it > 0uL },
        targetVersion = remoteUpdate?.latestVersion,
        // The build that ships with latestVersion; minBuild only when the server names no latest.
        targetBuild = remoteUpdate?.latestBuild ?: remoteUpdate?.minBuild,
    )
    val isSideload = remoteUpdate != null && config.installChannel != InstallChannel.PLAY
    val primaryLabel = if (isSideload) {
        val ver = remoteUpdate.latestVersion?.takeIf { it.isNotBlank() }
        if (ver != null) "Download v$ver APK" else "Download APK"
    } else {
        "Update"
    }
    val updateLabel = config.updateButtonLabel.ifBlank { primaryLabel }
    val note = remoteUpdate?.note?.takeIf { it.isNotBlank() }
    Column(
        Modifier.fillMaxSize().background(scheme.background).safeDrawingPadding().padding(start = 24.dp, end = 24.dp, top = 28.dp, bottom = 24.dp).testTag("update.required"),
    ) {
        Box(Modifier.padding(top = 22.dp, bottom = 24.dp).size(132.dp).background(scheme.primary, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
            Icon(Lucide.ArrowUp, null, Modifier.size(58.dp), tint = scheme.onPrimary)
        }
        Text("Update to keep using Vitap Mate", style = MaterialTheme.typography.displaySmallEmphasized.copy(lineHeight = 1.04.em))
        Text(
            "This version is no longer supported. Updating takes about a minute and keeps everything you have saved.",
            Modifier.padding(top = 12.dp),
            style = MaterialTheme.typography.bodyLarge,
            color = scheme.onSurfaceVariant,
        )
        if (versionPill != null) {
            Surface(
                Modifier.padding(top = 16.dp).testTag("update.required.version"),
                shape = CircleShape,
                color = scheme.surfaceContainerHigh,
            ) {
                Text(
                    versionPill,
                    Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                    style = MaterialTheme.typography.labelMedium.nums(),
                    color = scheme.onSurfaceVariant,
                )
            }
        }
        val preview = linkedNotice?.shortMessage?.takeIf { it.isNotBlank() } ?: note
        if (linkedNotice != null || note != null) {
            design.surface.Container(
                role = SurfaceRole.Card,
                modifier = Modifier.padding(top = 20.dp).fillMaxWidth(),
                shape = design.shapes.extraLargeIncreased,
                fill = AppTheme.colors.card,
                borderColor = null,
                onClick = null,
                padding = PaddingValues(start = Space.lg, end = Space.lg, top = Space.lg, bottom = if (onReadNote != null) Space.sm else Space.lg),
            ) {
                Column {
                    Text("What changed", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
                    linkedNotice?.title?.takeIf { it.isNotBlank() }?.let {
                        Text(it, Modifier.padding(top = Space.xs), style = MaterialTheme.typography.titleMediumEmphasized)
                    }
                    preview?.let {
                        Text(it, Modifier.padding(top = Space.xs), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant, maxLines = 4)
                    }
                    if (onReadNote != null) {
                        TextButton(
                            onClick = onReadNote,
                            modifier = Modifier.padding(top = Space.xs).offset(x = (-12).dp).testTag("update.required.note"),
                        ) {
                            Text("Read full note", style = MaterialTheme.typography.labelLargeEmphasized)
                        }
                    }
                }
            }
        }
        Spacer(Modifier.weight(1f))
        // Asking the store for the update can take seconds before its screen shows.
        var starting by remember { mutableStateOf(false) }
        val start: () -> Unit = {
            if (remoteUpdate != null) {
                host.openUpdateUrl(remoteUpdate.updateUrl)
            } else {
                starting = true
                scope.launch {
                    try {
                        host.openStoreForUpdate()
                    } finally {
                        starting = false
                    }
                }
            }
        }
        Button(
            onPress = start.takeUnless { starting },
            modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag("update.required.start"),
            prefix = Lucide.Download.takeUnless { starting },
        ) {
            if (starting) LoadingIndicator(Modifier.size(24.dp)) else Text(updateLabel, style = MaterialTheme.typography.titleMediumEmphasized)
        }
        // The store's name is already on the button when the label names it.
        if (!updateLabel.contains(host.updateStoreName)) {
            Text(
                "Opens ${host.updateStoreName}",
                Modifier.fillMaxWidth().padding(top = 12.dp),
                style = MaterialTheme.typography.labelMedium,
                color = scheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
        if (canBrowseOffline && onBrowseOffline != null) {
            Button(
                onPress = onBrowseOffline,
                modifier = Modifier.fillMaxWidth().padding(top = 12.dp).heightIn(min = 48.dp).testTag("update.required.offline"),
                variant = ButtonVariant.Tonal,
            ) {
                Text("Browse saved offline data", style = MaterialTheme.typography.labelLargeEmphasized)
            }
        }
    }
}

/** "v3.2.7 → v3.2.8"; builds only when the versions alone can't tell the two apart. */
private fun versionPill(currentVersion: String, currentBuild: ULong?, targetVersion: String?, targetBuild: ULong?): String? {
    val current = currentVersion.takeIf { it.isNotBlank() }
    val target = targetVersion?.takeIf { it.isNotBlank() }
    if (current != null && target != null && current != target) return "v$current → v$target"
    fun part(version: String?, build: ULong?) = listOfNotNull(version?.let { "v$it" }, build?.let { "($it)" }).joinToString(" ")
    val from = part(current, currentBuild)
    val to = part(target, targetBuild)
    return when {
        to.isEmpty() -> null
        from.isEmpty() -> to
        else -> "$from → $to"
    }
}
