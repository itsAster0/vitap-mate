package vitapmate.features.login

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.window.DialogProperties
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.observability.Log

/**
 * Picks a JSON file through Android's document picker and reads its bytes off the main thread.
 * Cancelling does nothing; unreadable files deliver `null` to [onPicked].
 */
@Composable
internal actual fun rememberJsonFilePicker(onPicked: (ByteArray?) -> Unit): () -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val currentOnPicked by rememberUpdatedState(onPicked)
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { picked: Uri? ->
        picked ?: return@rememberLauncherForActivityResult
        scope.launch {
            val bytes = try {
                withContext(Dispatchers.IO) {
                    context.contentResolver.openInputStream(picked)?.use { it.readBytes() }
                } ?: ByteArray(0)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // A picked file the provider won't open (OEM file managers, cloud drives).
                Log.warn("ui.gmail", "client file unreadable: ${e::class.simpleName}")
                null
            }
            currentOnPicked(bytes)
        }
    }
    return remember(launcher) {
        { launcher.launch(arrayOf("application/json", "application/octet-stream", "text/plain")) }
    }
}

/**
 * Opens a web link in Chrome, else the default browser (never the Gmail app: it has no forwarding
 * settings and would grab the link); returns true when a browser opened, or copies the link and
 * returns false when none is available.
 */
@Composable
internal actual fun rememberBrowserOpener(): (String) -> Boolean {
    val context = LocalContext.current
    return remember(context) { { url -> openInChromeAndroid(context, url) } }
}

internal actual fun fullScreenDialogProperties(): DialogProperties =
    DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)

private fun openInChromeAndroid(context: Context, url: String): Boolean {
    val uri = Uri.parse(url)
    fun open(pkg: String): Boolean = try {
        context.startActivity(Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE).setPackage(pkg))
        true
    } catch (_: ActivityNotFoundException) {
        // Try the next: the browser may be off or missing.
        false
    } catch (_: SecurityException) {
        // A browser that doesn't export its view activity to us: try the next.
        false
    }
    if (open(CHROME)) return true
    val browsable = Intent(Intent.ACTION_VIEW, Uri.parse("https://example.com")).addCategory(Intent.CATEGORY_BROWSABLE)
    val pm = context.packageManager
    // Needs the https <queries> entry in the manifest.
    val default = pm.resolveActivity(browsable, PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName
    val handles = pm.queryIntentActivities(browsable, PackageManager.MATCH_ALL).mapNotNull { it.activityInfo?.packageName }
    if (browsersFor(default, handles).any(::open)) return true
    copy("Link (no browser found)", url)
    return false
}
