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
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.core.ClientConfigView
import vitapmate.core.ClientUpdateInfo
import vitapmate.core.InstallChannel
import vitapmate.data.AppStore
import vitapmate.ui.nums

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun UpdateRequired(
    remoteUpdate: ClientUpdateInfo? = null,
    config: ClientConfigView = AppStore.view.clientConfig,
    canBrowseOffline: Boolean = false,
    onBrowseOffline: (() -> Unit)? = null,
    onReadNote: (() -> Unit)? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val host = LocalHostAppActions.current
    val scope = rememberCoroutineScope()
    val currentPart = buildString {
        if (config.appVersion.isNotBlank()) append("v${config.appVersion}")
        if (config.appBuild > 0uL) {
            if (isNotEmpty()) append(" ")
            append("(${config.appBuild})")
        }
    }
    val targetBuild = remoteUpdate?.minBuild ?: remoteUpdate?.latestBuild
    val targetPart = buildString {
        remoteUpdate?.latestVersion?.takeIf { it.isNotBlank() }?.let { append("v$it") }
        targetBuild?.let {
            if (isNotEmpty()) append(" ")
            append("($it)")
        }
    }
    val versionPill = when {
        currentPart.isNotEmpty() && targetPart.isNotEmpty() -> "$currentPart → $targetPart"
        targetPart.isNotEmpty() -> targetPart
        else -> null
    }
    val isSideload = remoteUpdate != null && config.installChannel != InstallChannel.PLAY
    val primaryLabel = if (isSideload) {
        val ver = remoteUpdate.latestVersion?.takeIf { it.isNotBlank() }
        if (ver != null) "Download v$ver APK" else "Download APK"
    } else {
        "Update"
    }
    Column(
        Modifier.fillMaxSize().background(scheme.background).safeDrawingPadding().padding(start = 24.dp, end = 24.dp, top = 28.dp, bottom = 24.dp).testTag("update.required"),
    ) {
        Box(Modifier.padding(top = 22.dp, bottom = 24.dp).size(132.dp).background(scheme.primary, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
            Icon(Lucide.ArrowUp, null, Modifier.size(58.dp), tint = scheme.onPrimary)
        }
        Text("Update to keep using Vitap Mate", style = MaterialTheme.typography.displaySmallEmphasized.copy(lineHeight = 1.04.em))
        Text(
            remoteUpdate?.note?.takeIf { it.isNotBlank() }
                ?: "This version is no longer supported. Updating takes about a minute and keeps everything you have saved.",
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
        if (onReadNote != null) {
            TextButton(
                onClick = onReadNote,
                modifier = Modifier.padding(top = 8.dp).testTag("update.required.note"),
                contentPadding = PaddingValues(horizontal = 4.dp, vertical = 6.dp),
            ) {
                Text("Read note", style = MaterialTheme.typography.labelLargeEmphasized)
            }
        }
        Spacer(Modifier.weight(1f))
        // Asking the store for the update can take seconds before its screen shows.
        var starting by remember { mutableStateOf(false) }
        Button(
            {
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
            },
            modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag("update.required.start"),
            enabled = !starting,
            shapes = ButtonDefaults.shapes(),
        ) {
            if (starting) LoadingIndicator(Modifier.size(24.dp)) else Text(primaryLabel, style = MaterialTheme.typography.titleMediumEmphasized)
        }
        Text(
            "Opens ${host.updateStoreName}",
            Modifier.fillMaxWidth().padding(top = 12.dp),
            style = MaterialTheme.typography.labelMedium,
            color = scheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        if (canBrowseOffline && onBrowseOffline != null) {
            TextButton(
                onClick = onBrowseOffline,
                modifier = Modifier.fillMaxWidth().padding(top = 8.dp).testTag("update.required.offline"),
            ) {
                Text("Browse saved offline data", style = MaterialTheme.typography.labelLargeEmphasized)
            }
        }
    }
}
