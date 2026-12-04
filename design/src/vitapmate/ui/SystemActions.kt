package vitapmate.ui

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.ContextCompat
import vitapmate.observability.Log

/**
 * Opens [intent], or shows a toast: some phones leave out a settings screen or a share target
 * that AOSP has. These stay on the main thread, as Android wants.
 */
fun Context.startSafely(intent: Intent, src: String): Boolean = runCatching { startActivity(intent) }
    .onFailure {
        Log.warn(src, "open failed: ${it::class.simpleName}", fields = mapOf("action" to intent.action.orEmpty()))
        showToast("Couldn't open that", "This phone has nothing to open it with.", tone = ToastTone.Error)
    }.isSuccess

/** Whether the app may post notifications (always true below Android 13). */
fun Context.canNotify(): Boolean =
    Build.VERSION.SDK_INT < 33 || ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

/** Puts [text] on the clipboard as [label]; false (logged, not the text) when the phone refuses, as with a very long text. */
fun Context.copyText(label: String, text: String): Boolean = runCatching {
    getSystemService(ClipboardManager::class.java)!!.setPrimaryClip(ClipData.newPlainText(label, text))
}.onFailure {
    Log.warn("ui", "copy failed: ${it::class.simpleName}", fields = mapOf("label" to label))
    showToast("Couldn't copy", "Please try again.", tone = ToastTone.Error)
}.isSuccess
