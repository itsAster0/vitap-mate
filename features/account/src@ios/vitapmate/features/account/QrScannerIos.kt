@file:OptIn(ExperimentalForeignApi::class)

package vitapmate.features.account

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.useContents
import platform.AVFoundation.AVAuthorizationStatusAuthorized
import platform.AVFoundation.AVAuthorizationStatusNotDetermined
import platform.AVFoundation.AVCaptureConnection
import platform.AVFoundation.AVCaptureDevice
import platform.AVFoundation.AVCaptureDeviceInput
import platform.AVFoundation.AVCaptureMetadataOutput
import platform.AVFoundation.AVCaptureMetadataOutputObjectsDelegateProtocol
import platform.AVFoundation.AVCaptureOutput
import platform.AVFoundation.AVCaptureSession
import platform.AVFoundation.AVCaptureVideoPreviewLayer
import platform.AVFoundation.AVLayerVideoGravityResizeAspectFill
import platform.AVFoundation.AVMediaTypeVideo
import platform.AVFoundation.AVMetadataMachineReadableCodeObject
import platform.AVFoundation.AVMetadataObjectTypeQRCode
import platform.AVFoundation.authorizationStatusForMediaType
import platform.AVFoundation.requestAccessForMediaType
import platform.CoreGraphics.CGRectMake
import platform.UIKit.UIAction
import platform.UIKit.UIButton
import platform.UIKit.UIButtonTypeSystem
import platform.UIKit.UIColor
import platform.UIKit.UIControlEventTouchUpInside
import platform.UIKit.UIControlStateNormal
import platform.UIKit.UIModalPresentationFullScreen
import platform.UIKit.UIViewController
import platform.darwin.dispatch_async
import platform.darwin.dispatch_get_global_queue
import platform.darwin.dispatch_get_main_queue
import vitapmate.platform.postMain
import vitapmate.platform.topViewController

/**
 * Presents a camera QR scanner using [AVCaptureSession] and [AVCaptureMetadataOutput]. Devices
 * without a camera (such as the iOS Simulator) or denied camera permission report [onUnavailable]
 * cleanly so the caller can fall back to manual code paste.
 */
@Composable
internal actual fun rememberQrScannerPlatform(
    onResult: (String) -> Unit,
    onUnavailable: (String) -> Unit,
): () -> Unit {
    val currentOnResult by rememberUpdatedState(onResult)
    val currentOnUnavailable by rememberUpdatedState(onUnavailable)
    return remember {
        {
            val device = AVCaptureDevice.defaultDeviceWithMediaType(AVMediaTypeVideo)
            if (device == null) {
                currentOnUnavailable("no_camera")
            } else {
                when (AVCaptureDevice.authorizationStatusForMediaType(AVMediaTypeVideo)) {
                    AVAuthorizationStatusAuthorized -> presentQrScanner(device, currentOnResult, currentOnUnavailable)
                    AVAuthorizationStatusNotDetermined -> {
                        AVCaptureDevice.requestAccessForMediaType(AVMediaTypeVideo) { granted ->
                            postMain {
                                if (granted) presentQrScanner(device, currentOnResult, currentOnUnavailable)
                                else currentOnUnavailable("camera_denied")
                            }
                        }
                    }
                    else -> currentOnUnavailable("camera_denied")
                }
            }
        }
    }
}

private fun presentQrScanner(
    device: AVCaptureDevice,
    onResult: (String) -> Unit,
    onUnavailable: (String) -> Unit,
) {
    val top = topViewController()
    if (top == null) {
        onUnavailable("no_screen")
        return
    }
    val session = AVCaptureSession()
    val input = AVCaptureDeviceInput.deviceInputWithDevice(device, error = null)
    val output = AVCaptureMetadataOutput()
    if (input == null || !session.canAddInput(input) || !session.canAddOutput(output)) {
        onUnavailable("camera_error")
        return
    }
    session.addInput(input)
    session.addOutput(output)
    val controller = QrScannerViewController(session, output, onResult).apply {
        modalPresentationStyle = UIModalPresentationFullScreen
    }
    top.presentViewController(controller, animated = true, completion = null)
}

private class QrScannerViewController(
    private val session: AVCaptureSession,
    private val output: AVCaptureMetadataOutput,
    private val onResult: (String) -> Unit,
) : UIViewController(nibName = null, bundle = null), AVCaptureMetadataOutputObjectsDelegateProtocol {
    private var previewLayer: AVCaptureVideoPreviewLayer? = null
    private var closeButton: UIButton? = null
    private var delivered = false

    override fun viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor.blackColor
        output.setMetadataObjectsDelegate(this, queue = dispatch_get_main_queue())
        output.metadataObjectTypes = listOf(AVMetadataObjectTypeQRCode)

        val preview = AVCaptureVideoPreviewLayer(session = session).apply {
            videoGravity = AVLayerVideoGravityResizeAspectFill
            frame = view.bounds
        }
        view.layer.addSublayer(preview)
        previewLayer = preview

        val button = UIButton.buttonWithType(UIButtonTypeSystem).apply {
            setTitle("Cancel", forState = UIControlStateNormal)
            setTitleColor(UIColor.whiteColor, forState = UIControlStateNormal)
            backgroundColor = UIColor.colorWithWhite(0.0, alpha = 0.55)
            layer.cornerRadius = 18.0
            addAction(
                UIAction.actionWithHandler { _ ->
                    session.stopRunning()
                    dismissViewControllerAnimated(true, completion = null)
                },
                forControlEvents = UIControlEventTouchUpInside,
            )
        }
        view.addSubview(button)
        closeButton = button

        dispatch_async(dispatch_get_global_queue(0, 0u)) { session.startRunning() }
    }

    override fun viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        previewLayer?.frame = view.bounds
        val topInset = view.safeAreaInsets.useContents { top }
        val width = view.bounds.useContents { size.width }
        closeButton?.setFrame(CGRectMake(width - 96.0, topInset + 16.0, 80.0, 36.0))
    }

    override fun viewWillDisappear(animated: Boolean) {
        super.viewWillDisappear(animated)
        if (session.running) session.stopRunning()
    }

    override fun captureOutput(
        output: AVCaptureOutput,
        didOutputMetadataObjects: List<*>,
        fromConnection: AVCaptureConnection,
    ) {
        if (delivered) return
        val code = didOutputMetadataObjects
            .filterIsInstance<AVMetadataMachineReadableCodeObject>()
            .firstNotNullOfOrNull { it.stringValue }
            ?: return
        delivered = true
        session.stopRunning()
        dismissViewControllerAnimated(true) { onResult(code) }
    }
}
