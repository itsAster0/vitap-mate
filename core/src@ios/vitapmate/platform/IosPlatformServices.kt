@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.platform

import kotlin.concurrent.Volatile
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.useContents
import platform.CoreGraphics.CGRectMake
import platform.Foundation.NSFileManager
import platform.Foundation.NSFileSize
import platform.Foundation.NSNumber
import platform.Foundation.NSURL
import platform.QuickLook.QLPreviewController
import platform.QuickLook.QLPreviewControllerDataSourceProtocol
import platform.QuickLook.QLPreviewItemProtocol
import platform.UIKit.UIActivityViewController
import platform.UIKit.UIApplication
import platform.UIKit.UIImpactFeedbackGenerator
import platform.UIKit.UIImpactFeedbackStyle
import platform.UIKit.UINotificationFeedbackGenerator
import platform.UIKit.UINotificationFeedbackType
import platform.UIKit.UIPasteboard
import platform.UIKit.UIPrintInfo
import platform.UIKit.UIPrintInteractionController
import platform.UIKit.UISelectionFeedbackGenerator
import platform.UIKit.UIViewController
import platform.UIKit.UIWindow
import platform.UIKit.UIWindowScene
import platform.UIKit.popoverPresentationController
import platform.UserNotifications.UNAuthorizationStatusAuthorized
import platform.UserNotifications.UNAuthorizationStatusEphemeral
import platform.UserNotifications.UNAuthorizationStatusProvisional
import platform.UserNotifications.UNUserNotificationCenter
import platform.darwin.DISPATCH_TIME_NOW
import platform.darwin.NSEC_PER_SEC
import platform.darwin.NSInteger
import platform.darwin.NSObject
import platform.darwin.dispatch_semaphore_create
import platform.darwin.dispatch_semaphore_signal
import platform.darwin.dispatch_semaphore_wait
import platform.darwin.dispatch_time
import vitapmate.data.IosPdf
import vitapmate.data.PdfTable
import vitapmate.data.Settings
import vitapmate.observability.Log

object IosPlatformServices {
    /** Passwords stay at the no-op: iOS's AutoFill offers to save and fill them itself. */
    fun install() = Platform.install(actions = IosPlatformActions, pdf = IosPlatformPdf, biometricFetch = IosBiometricFetch)
}

/** The screen on top, to present from. Main thread only. */
fun topViewController(): UIViewController? {
    val windows = UIApplication.sharedApplication.connectedScenes.filterIsInstance<UIWindowScene>().flatMap { it.windows.filterIsInstance<UIWindow>() }
    val root = (windows.firstOrNull { it.keyWindow } ?: windows.firstOrNull())?.rootViewController
    return generateSequence(root) { it.presentedViewController }.lastOrNull()
}

private fun onMain(block: () -> Unit) = if (isMainThread()) block() else postMain(block)

/** Presents what [make] builds over the current screen. */
private fun present(src: String, make: () -> UIViewController) = onMain {
    val top = topViewController() ?: return@onMain Log.warn(src, "open failed: no screen")
    val next = make()
    // An iPad shows it as a popover, which must point somewhere.
    next.popoverPresentationController?.apply {
        sourceView = top.view
        sourceRect = top.view.bounds.useContents { CGRectMake(size.width / 2, size.height / 2, 0.0, 0.0) }
        permittedArrowDirections = 0u
    }
    top.presentViewController(next, animated = true, completion = null)
}

/** [path] from [vitapmate.data.Docs.pathOf], a cache file or a `file://` URL; null when there is no such file. */
private fun fileUrl(path: String): NSURL? {
    val url = if (path.startsWith("file://")) NSURL.URLWithString(path) else NSURL.fileURLWithPath(absolutePath(path))
    return url?.takeIf { it.path?.let(::fileExists) == true }
}

private fun share(items: List<Any>, src: String): Boolean {
    if (items.isEmpty()) return false
    present(src) { UIActivityViewController(items, null) }
    return true
}

private object IosPlatformActions : PlatformActions {
    override val capabilities = PlatformCapabilities(
        dynamicWallpaper = false,
        liveUpdates = false,
        classMode = false,
        assistant = false,
        calendarSync = false,
        appIconChange = false,
        downloadFolderPicker = false,
        backgroundSync = false,
        httpEngineToggle = false,
    )

    // QLPreviewController holds its source weakly.
    private var preview: PreviewSource? = null

    override fun copyText(label: String, text: String): Boolean {
        UIPasteboard.generalPasteboard.string = text
        return true
    }

    override fun openUrl(url: String): Boolean {
        val link = NSURL.URLWithString(url) ?: return false
        onMain {
            UIApplication.sharedApplication.openURL(link, emptyMap<Any?, Any>()) { opened -> if (!opened) Log.warn("open_url", "link not opened") }
        }
        return true
    }

    override fun openMailApp(): Boolean {
        val gmail = NSURL.URLWithString("googlegmail://")
        val target = gmail?.takeIf { UIApplication.sharedApplication.canOpenURL(it) } ?: NSURL.URLWithString("message://") ?: return false
        onMain {
            UIApplication.sharedApplication.openURL(target, emptyMap<Any?, Any>()) { opened -> if (!opened) Log.warn("open_mail", "mail not opened") }
        }
        return true
    }

    /** The answer comes on another thread in a few ms, so waiting here is safe on any thread. */
    override fun canNotify(): Boolean {
        val answer = Answer()
        val ready = dispatch_semaphore_create(0)
        UNUserNotificationCenter.currentNotificationCenter().getNotificationSettingsWithCompletionHandler { settings ->
            answer.yes = settings?.authorizationStatus in setOf(UNAuthorizationStatusAuthorized, UNAuthorizationStatusProvisional, UNAuthorizationStatusEphemeral)
            dispatch_semaphore_signal(ready)
        }
        dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC.toLong()))
        return answer.yes
    }

    private class Answer {
        @Volatile var yes = false
    }

    override fun shareText(title: String, text: String): Boolean = share(listOf(text), "share_text")

    override fun shareFile(path: String, mime: String, title: String): Boolean = share(listOfNotNull(fileUrl(path)), "share_file")

    override fun shareFiles(paths: List<String>, mime: String, title: String): Boolean = share(paths.mapNotNull(::fileUrl), "share_files")

    override fun openFile(path: String, mime: String): Boolean {
        val url = fileUrl(path) ?: return false
        present("open_file") {
            val source = PreviewSource(url).also { preview = it }
            QLPreviewController().apply { dataSource = source }
        }
        return true
    }

    override fun haptic(kind: HapticKind) {
        if (!Settings.current.haptics) return
        onMain {
            when (kind) {
                HapticKind.TICK, HapticKind.TOGGLE_ON, HapticKind.TOGGLE_OFF -> UISelectionFeedbackGenerator().selectionChanged()
                HapticKind.CONFIRM -> UINotificationFeedbackGenerator().notificationOccurred(UINotificationFeedbackType.UINotificationFeedbackTypeSuccess)
                HapticKind.REJECT -> UINotificationFeedbackGenerator().notificationOccurred(UINotificationFeedbackType.UINotificationFeedbackTypeError)
                HapticKind.THRESHOLD, HapticKind.OPEN -> UIImpactFeedbackGenerator(UIImpactFeedbackStyle.UIImpactFeedbackStyleLight).impactOccurred()
                HapticKind.LONG_PRESS -> UIImpactFeedbackGenerator(UIImpactFeedbackStyle.UIImpactFeedbackStyleMedium).impactOccurred()
            }
        }
    }
}

private class PreviewSource(private val url: NSURL) : NSObject(), QLPreviewControllerDataSourceProtocol {
    override fun numberOfPreviewItemsInPreviewController(controller: QLPreviewController): NSInteger = 1

    override fun previewController(controller: QLPreviewController, previewItemAtIndex: NSInteger): QLPreviewItemProtocol = url as QLPreviewItemProtocol
}

private object IosPlatformPdf : PlatformPdf {
    override fun write(name: String, title: String, lines: List<String>, tables: List<PdfTable>): String {
        makeFolder("$cacheDir/share")
        return "$cacheDir/share/$name.pdf".also { IosPdf.write(it, title, lines, tables) }
    }

    override fun share(path: String) {
        share(listOfNotNull(fileUrl(path)), "share_pdf")
    }

    override fun print(path: String) = onMain {
        val url = fileUrl(path) ?: return@onMain
        UIPrintInteractionController.sharedPrintController().apply {
            printInfo = UIPrintInfo.printInfo().apply { jobName = path.substringAfterLast('/').substringBeforeLast('.') }
            printingItem = url
            presentAnimated(true, completionHandler = null)
        }
    }

    override fun fileSize(path: String): Long =
        (NSFileManager.defaultManager.attributesOfItemAtPath(path, error = null)?.get(NSFileSize) as? NSNumber)?.longLongValue ?: 0L
}
