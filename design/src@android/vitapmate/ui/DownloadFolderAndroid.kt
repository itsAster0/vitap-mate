package vitapmate.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import vitapmate.data.Downloads

internal actual const val DOWNLOAD_DEFAULT_LABEL: String = Downloads.DEFAULT_LABEL

@Composable
internal actual fun rememberDownloadFolderPicker(
    onDone: () -> Unit,
    onCancelled: () -> Unit,
): () -> Unit {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree: Uri? ->
        if (tree != null) chooseDownloadFolder(tree) else onCancelled()
        onDone()
    }
    return { picker.launch(null) }
}

internal actual fun chooseDefaultDownloadFolder() {
    chooseDownloadFolder(null)
}

internal actual fun hasPendingDownloadFolderPrompt(): Boolean = Downloads.prompt != null

internal actual fun dismissDownloadFolderPrompt() {
    Downloads.choose(null)
}

private fun chooseDownloadFolder(tree: Uri?) = Downloads.choose(tree) { failed ->
    showToast("Some files didn't move", "$failed file${if (failed == 1) "" else "s"} stayed in your previous folder.")
}
