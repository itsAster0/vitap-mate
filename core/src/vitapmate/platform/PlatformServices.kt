package vitapmate.platform

import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flowOf
import vitapmate.data.PdfTable

enum class HapticKind {
    TICK,
    TOGGLE_ON,
    TOGGLE_OFF,
    CONFIRM,
    REJECT,
    THRESHOLD,
    LONG_PRESS,
    OPEN,
}

data class PlatformCapabilities(
    val dynamicWallpaper: Boolean,
    val liveUpdates: Boolean,
    val classMode: Boolean,
    val assistant: Boolean,
    val calendarSync: Boolean,
    val appIconChange: Boolean,
    val downloadFolderPicker: Boolean,
    val backgroundSync: Boolean,
    val httpEngineToggle: Boolean,
)

interface PlatformActions {
    val capabilities: PlatformCapabilities
    fun copyText(label: String, text: String): Boolean
    fun readClipboardText(): String? = null
    fun openUrl(url: String): Boolean
    fun openMailApp(): Boolean = false
    fun canNotify(): Boolean
    fun shareText(title: String, text: String): Boolean
    fun shareFile(path: String, mime: String, title: String): Boolean
    fun shareFiles(paths: List<String>, mime: String, title: String): Boolean
    fun openFile(path: String, mime: String): Boolean
    fun haptic(kind: HapticKind)
}

interface PlatformPdf {
    fun write(name: String, title: String, lines: List<String>, tables: List<PdfTable>): String
    fun share(path: String)
    fun print(path: String)
    fun fileSize(path: String): Long
}

interface PlatformPasswords {
    fun offerSave(username: String, password: String)
    suspend fun pick(): Pair<String, String>?
}

data class BiometricFetchState(
    val running: Boolean,
    val enqueued: Boolean,
    val succeeded: Boolean,
    val failed: Boolean,
    val done: Int,
    val total: Int,
)

interface PlatformBiometricFetch {
    fun start(semester: String, days: List<Int>)
    fun state(semester: String): Flow<BiometricFetchState?>
}

private val DefaultCapabilities = PlatformCapabilities(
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

private object NoOpPlatformActions : PlatformActions {
    override val capabilities: PlatformCapabilities = DefaultCapabilities
    override fun copyText(label: String, text: String): Boolean = false
    override fun openUrl(url: String): Boolean = false
    override fun canNotify(): Boolean = false
    override fun shareText(title: String, text: String): Boolean = false
    override fun shareFile(path: String, mime: String, title: String): Boolean = false
    override fun shareFiles(paths: List<String>, mime: String, title: String): Boolean = false
    override fun openFile(path: String, mime: String): Boolean = false
    override fun haptic(kind: HapticKind) = Unit
}

private object NoOpPlatformPdf : PlatformPdf {
    override fun write(name: String, title: String, lines: List<String>, tables: List<PdfTable>): String =
        error("PlatformPdf is not installed")
    override fun share(path: String) = Unit
    override fun print(path: String) = Unit
    override fun fileSize(path: String): Long = 0L
}

private object NoOpPlatformPasswords : PlatformPasswords {
    override fun offerSave(username: String, password: String) = Unit
    override suspend fun pick(): Pair<String, String>? = null
}

private object NoOpPlatformBiometricFetch : PlatformBiometricFetch {
    override fun start(semester: String, days: List<Int>) = Unit
    override fun state(semester: String): Flow<BiometricFetchState?> = flowOf(null)
}

/**
 * Process-wide registry of coarse platform services (installed at app start by the host shell).
 * Defaults to safe no-op implementations so unit tests run without platform setup.
 */
object Platform {
    private val actionsRef = AtomicRef<PlatformActions>(NoOpPlatformActions)
    private val pdfRef = AtomicRef<PlatformPdf>(NoOpPlatformPdf)
    private val passwordsRef = AtomicRef<PlatformPasswords>(NoOpPlatformPasswords)
    private val biometricFetchRef = AtomicRef<PlatformBiometricFetch>(NoOpPlatformBiometricFetch)

    val actions: PlatformActions get() = actionsRef.get()
    val pdf: PlatformPdf get() = pdfRef.get()
    val passwords: PlatformPasswords get() = passwordsRef.get()
    val biometricFetch: PlatformBiometricFetch get() = biometricFetchRef.get()

    fun install(
        actions: PlatformActions = NoOpPlatformActions,
        pdf: PlatformPdf = NoOpPlatformPdf,
        passwords: PlatformPasswords = NoOpPlatformPasswords,
        biometricFetch: PlatformBiometricFetch = NoOpPlatformBiometricFetch,
    ) {
        actionsRef.set(actions)
        pdfRef.set(pdf)
        passwordsRef.set(passwords)
        biometricFetchRef.set(biometricFetch)
    }
}
