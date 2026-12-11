package vitapmate.platform

import android.Manifest
import android.app.Activity
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.view.HapticFeedbackConstants as H
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.work.WorkInfo
import java.io.File
import java.lang.ref.WeakReference
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import vitapmate.data.BiometricFetch
import vitapmate.data.BiometricFetchWorker
import vitapmate.data.PdfExport
import vitapmate.data.PdfTable
import vitapmate.data.SavedPasswords
import vitapmate.data.Settings
import vitapmate.observability.Log

object AndroidPlatformServices {
    private val activityRef = AtomicRef<WeakReference<Activity>?>(null)

    fun install(context: Context) {
        val app = context.applicationContext
        attachRuntimeContext(app)
        val activityProvider: () -> Activity? = { activityRef.get()?.get()?.takeIf { !it.isFinishing && !it.isDestroyed } }
        Platform.install(
            actions = AndroidPlatformActions(app, activityProvider),
            pdf = AndroidPlatformPdf(app, activityProvider),
            passwords = AndroidPlatformPasswords(activityProvider),
            biometricFetch = AndroidPlatformBiometricFetch(app),
        )
    }

    fun attachActivity(activity: Activity) {
        activityRef.set(WeakReference(activity))
    }

    fun detachActivity(activity: Activity) {
        val current = activityRef.get()?.get()
        if (current === activity) {
            activityRef.set(null)
        }
    }
}

private class AndroidPlatformActions(
    private val app: Context,
    private val activityProvider: () -> Activity?,
) : PlatformActions {
    override val capabilities: PlatformCapabilities = PlatformCapabilities(
        dynamicWallpaper = Build.VERSION.SDK_INT >= 31,
        liveUpdates = true,
        classMode = true,
        assistant = true,
        calendarSync = true,
        appIconChange = true,
        downloadFolderPicker = true,
        backgroundSync = true,
        httpEngineToggle = Build.VERSION.SDK_INT >= 34,
    )

    override fun copyText(label: String, text: String): Boolean = runCatching {
        app.getSystemService(ClipboardManager::class.java)!!.setPrimaryClip(ClipData.newPlainText(label, text))
    }.onFailure {
        Log.warn("ui", "copy failed: ${it::class.simpleName}", fields = mapOf("label" to label))
    }.isSuccess

    override fun readClipboardText(): String? = runCatching {
        val cm = app.getSystemService(ClipboardManager::class.java) ?: return null
        if (!cm.hasPrimaryClip()) return null
        val desc = cm.primaryClipDescription
        if (desc != null && !desc.hasMimeType(ClipDescription.MIMETYPE_TEXT_PLAIN) && !desc.hasMimeType(ClipDescription.MIMETYPE_TEXT_HTML)) {
            return null
        }
        cm.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(app)?.toString()?.trim()?.takeIf { it.isNotEmpty() }
    }.getOrNull()

    override fun openUrl(url: String): Boolean =
        startIntent(Intent(Intent.ACTION_VIEW, Uri.parse(url)), "open_url")

    override fun openMailApp(): Boolean {
        val selector = Intent.makeMainSelectorActivity(Intent.ACTION_MAIN, Intent.CATEGORY_APP_EMAIL)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (startIntent(selector, "open_mail")) return true
        val fallback = Intent(Intent.ACTION_MAIN)
            .addCategory(Intent.CATEGORY_APP_EMAIL)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return startIntent(fallback, "open_mail")
    }

    override fun canNotify(): Boolean =
        Build.VERSION.SDK_INT < 33 || ContextCompat.checkSelfPermission(app, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    override fun shareText(title: String, text: String): Boolean {
        val send = Intent(Intent.ACTION_SEND)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_TEXT, text)
        return startIntent(Intent.createChooser(send, title), "share_text")
    }

    override fun shareFile(path: String, mime: String, title: String): Boolean {
        val uri = runCatching { resolveUri(path) }.getOrNull() ?: return false
        val send = Intent(Intent.ACTION_SEND)
            .setType(mime)
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(title, uri)
        return startIntent(Intent.createChooser(send, title), "share_file")
    }

    override fun shareFiles(paths: List<String>, mime: String, title: String): Boolean {
        if (paths.isEmpty()) return false
        if (paths.size == 1) return shareFile(paths.first(), mime, title)
        val uris = ArrayList(paths.mapNotNull { runCatching { resolveUri(it) }.getOrNull() })
        if (uris.isEmpty()) return false
        val send = Intent(Intent.ACTION_SEND_MULTIPLE)
            .setType(mime)
            .putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        val clip = ClipData.newRawUri(title, uris.first())
        for (i in 1 until uris.size) clip.addItem(ClipData.Item(uris[i]))
        send.clipData = clip
        return startIntent(Intent.createChooser(send, title), "share_files")
    }

    override fun openFile(path: String, mime: String): Boolean {
        val uri = runCatching { resolveUri(path) }.getOrNull() ?: return false
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, mime)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return startIntent(view, "open_file")
    }

    override fun haptic(kind: HapticKind) {
        if (!Settings.current.haptics) return
        val view = activityProvider()?.window?.decorView ?: return
        view.performHapticFeedback(hapticConstant(kind))
    }

    private fun resolveUri(path: String): Uri =
        if (path.startsWith("content://") || path.startsWith("file://")) Uri.parse(path)
        else FileProvider.getUriForFile(app, "${app.packageName}.logs", File(path))

    private fun startIntent(intent: Intent, src: String): Boolean {
        val host = activityProvider()
        val target = if (host != null) {
            host
        } else {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            app
        }
        return runCatching { target.startActivity(intent) }
            .onFailure { Log.warn(src, "open failed: ${it::class.simpleName}", fields = mapOf("action" to intent.action.orEmpty())) }
            .isSuccess
    }
}

private class AndroidPlatformPdf(
    private val app: Context,
    private val activityProvider: () -> Activity?,
) : PlatformPdf {
    override fun write(name: String, title: String, lines: List<String>, tables: List<PdfTable>): String =
        PdfExport.write(app, name, title, lines, tables).path

    override fun share(path: String) {
        PdfExport.share(activityProvider() ?: app, File(path))
    }

    override fun print(path: String) {
        PdfExport.print(activityProvider() ?: app, File(path))
    }

    override fun fileSize(path: String): Long = File(path).length()
}

private class AndroidPlatformPasswords(
    private val activityProvider: () -> Activity?,
) : PlatformPasswords {
    override fun offerSave(username: String, password: String) {
        activityProvider()?.let { SavedPasswords.offerSave(it, username, password) }
    }

    override suspend fun pick(): Pair<String, String>? =
        activityProvider()?.let { SavedPasswords.pick(it) }
}

private class AndroidPlatformBiometricFetch(private val app: Context) : PlatformBiometricFetch {
    override fun start(semester: String, days: List<Int>) {
        BiometricFetch.start(app, semester, days)
    }

    override fun state(semester: String): Flow<BiometricFetchState?> =
        BiometricFetch.state(app, semester).map { info ->
            info?.let {
                BiometricFetchState(
                    running = it.state == WorkInfo.State.RUNNING,
                    enqueued = it.state == WorkInfo.State.ENQUEUED || it.state == WorkInfo.State.BLOCKED,
                    succeeded = it.state == WorkInfo.State.SUCCEEDED,
                    failed = it.state == WorkInfo.State.FAILED,
                    done = it.progress.getInt(BiometricFetchWorker.DONE, 0),
                    total = it.progress.getInt(BiometricFetchWorker.TOTAL, 0),
                )
            }
        }
}

private fun hapticConstant(kind: HapticKind): Int = when (kind) {
    HapticKind.TICK -> if (Build.VERSION.SDK_INT >= 34) H.SEGMENT_TICK else H.CLOCK_TICK
    HapticKind.TOGGLE_ON -> if (Build.VERSION.SDK_INT >= 34) H.TOGGLE_ON else H.CLOCK_TICK
    HapticKind.TOGGLE_OFF -> if (Build.VERSION.SDK_INT >= 34) H.TOGGLE_OFF else H.CLOCK_TICK
    HapticKind.CONFIRM -> if (Build.VERSION.SDK_INT >= 30) H.CONFIRM else H.CONTEXT_CLICK
    HapticKind.REJECT -> if (Build.VERSION.SDK_INT >= 30) H.REJECT else H.LONG_PRESS
    HapticKind.THRESHOLD -> if (Build.VERSION.SDK_INT >= 34) H.GESTURE_THRESHOLD_ACTIVATE else H.CONTEXT_CLICK
    HapticKind.LONG_PRESS -> H.LONG_PRESS
    HapticKind.OPEN -> H.CONTEXT_CLICK
}
