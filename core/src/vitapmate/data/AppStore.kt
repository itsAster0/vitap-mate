package vitapmate.data

import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import vitapmate.core.AccountStatus
import vitapmate.core.AppPhase
import vitapmate.core.AutofillState
import vitapmate.core.ConsentAsk
import vitapmate.core.Core
import vitapmate.core.DownloadFolder
import vitapmate.core.Forwarding
import vitapmate.core.ForwardingAutofill
import vitapmate.core.ForwardingReadiness
import vitapmate.core.ForwardingUses
import vitapmate.core.GmailAutofill
import vitapmate.core.SemesterState
import vitapmate.core.Setup
import vitapmate.core.ShellListener
import vitapmate.core.ShellView
import vitapmate.core.ShellWatch
import vitapmate.core.Standing
import vitapmate.core.SyncHealth
import vitapmate.core.ThemeMode
import vitapmate.core.TimetableViewMode
import vitapmate.core.VitianBackup
import vitapmate.core.VitianStatus
import vitapmate.core.shellBoot
import vitapmate.core.Settings as RustSettings

/**
 * What the shell shows of Rust ([ShellView], `shell.rs`): the phase, account, settings, semesters,
 * sync health, Fetch all, activity, unseen changes and the open prompts. Rust pushes every change
 * from one task, in order and coalesced; screens read [view]. Kotlin writes only what Rust can't
 * push: the settings before the core starts ([boot], then each setter's result) and a core that
 * failed to start ([bootFailed]).
 */
object AppStore : ShellListener {
    // Pure-Kotlin placeholder so touching AppStore on Main before core-init never loads the .so.
    private val views = MutableStateFlow(initialBootView())

    val flow: StateFlow<ShellView> = views.asStateFlow()

    var view by mutableStateOf(views.value)
        private set

    /** Held so the pushes go on for the life of the process. */
    private var watch: ShellWatch? = null

    /** Completed once Rust's first [ShellView] lands (docs, gmail, forwarding, etc.). */
    private val synced = CompletableDeferred<Unit>()

    private val mainLooper: Looper? by lazy { runCatching { Looper.getMainLooper() }.getOrNull() }
    private val main: Handler? by lazy { mainLooper?.let(::Handler) }

    // Main thread only (when Android Looper is present).
    private var lastUser: String? = null
    private var lastSemester: String? = null

    private fun applyView(next: ShellView) {
        val nextUser = next.account.username
        val nextSemester = (next.semesters as? SemesterState.Ready)?.semesters?.selected
        if (nextUser != lastUser || nextSemester != lastSemester) {
            if (lastUser != null || lastSemester != null) Histories.clear()
            lastUser = nextUser
            lastSemester = nextSemester
        }
        view = next
    }

    private fun set(next: ShellView) {
        synchronized(this) { views.value = next }
        val looper = mainLooper
        val handler = main
        // Compose state is written on main only; the post reads the newest view, so a burst lands once.
        if (looper == null || handler == null || Looper.myLooper() == looper) {
            applyView(next)
        } else {
            handler.post { applyView(views.value) }
        }
    }

    override fun onShell(view: ShellView) {
        set(view)
        synced.complete(Unit)
    }

    suspend fun awaitSync() = synced.await()

    internal fun follow(core: Core) {
        watch = core.watchShell(this)
    }

    internal fun settings(settings: RustSettings) = synchronized(this) { set(views.value.copy(settings = settings)) }

    internal fun boot(settings: RustSettings) = set(shellBoot(settings))

    internal fun bootFailed(reason: String) = synchronized(this) { set(views.value.copy(phase = AppPhase.BootFailed(reason))) }
}

private fun initialBootView(): ShellView = ShellView(
    version = 0uL,
    phase = AppPhase.Booting,
    account = AccountStatus.SignedOut,
    settings = RustSettings(
        showSkipAdvice = false,
        calculatedInsights = false,
        storageNoteSeen = false,
        otpSource = null,
        haptics = true,
        autoRefresh = true,
        showBackgroundErrors = false,
        timetableView = TimetableViewMode.AGENDA,
        themeMode = ThemeMode.SYSTEM,
        colorChoice = null,
        pureBlack = false,
        displaySize = 100,
        avatarPath = null,
        navTabs = listOf("timetable", "attendance", "more"),
        developerEnabled = false,
        inspectTraffic = false,
        httpEngine = true,
        backgroundSync = false,
        liveUpdates = false,
        classMode = false,
        assistant = false,
        calendarSync = false,
        setup = Setup.NOT_YET,
        student = null,
        wrappedSeen = emptyList(),
        wrappedHideGrades = emptyList(),
        wrappedHideName = false,
        wrappedHideHostel = false,
        syncHours = 3,
        syncHealth = SyncHealth.Active(0u),
        syncCourse = null,
        notifyOff = emptyList(),
        tuned = emptyMap(),
        vtopCompact = true,
        vtopDesktop = false,
        semesterPicker = true,
        outingContact = null,
        downloadFolder = DownloadFolder.Unasked,
        messTimings = null,
        messSheet = null,
        designConfig = null,
    ),
    semesters = SemesterState.None,
    syncHealth = SyncHealth.Active(0u),
    syncPaused = null,
    fetchAllRunning = false,
    fetchAllStatus = null,
    activity = emptyList(),
    unseenChanges = 0u,
    consent = ConsentAsk.None,
    otp = null,
    docs = emptyList(),
    gmail = null,
    forwarding = Forwarding.Off("", ForwardingReadiness.OFF, ForwardingUses(usableForAutofill = false, readyForSync = false)),
    autofill = AutofillState(null, ForwardingAutofill.OFF, GmailAutofill.DISCONNECTED),
    vitian = VitianBackup(available = false, enabled = false, status = VitianStatus.Disconnected, lastUsedAt = null),
    discordUrl = null,
)

val AccountStatus.username: String? get() = (this as? AccountStatus.SignedIn)?.username

val AccountStatus.rejected: Boolean get() = (this as? AccountStatus.SignedIn)?.standing is Standing.PasswordRejected

val AccountStatus.demo: Boolean get() = (this as? AccountStatus.SignedIn)?.standing == Standing.Demo
