package vitapmate.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import vitapmate.data.Downloads

internal const val DOWNLOAD_DEFAULT_LABEL: String = Downloads.DEFAULT_LABEL

@Composable
internal fun rememberDownloadFolderPicker(
    onDone: () -> Unit,
    onCancelled: () -> Unit,
): () -> Unit {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree: Uri? ->
        if (tree != null) chooseDownloadFolder(tree) else onCancelled()
        onDone()
    }
    return { picker.launch(null) }
}

internal fun chooseDefaultDownloadFolder() {
    chooseDownloadFolder(null)
}

internal fun hasPendingDownloadFolderPrompt(): Boolean = Downloads.prompt != null

internal fun dismissDownloadFolderPrompt() {
    Downloads.choose(null)
}

private fun chooseDownloadFolder(tree: Uri?) = Downloads.choose(tree) { failed ->
    showToast("Some files didn't move", "$failed file${if (failed == 1) "" else "s"} stayed in your previous folder.")
}
