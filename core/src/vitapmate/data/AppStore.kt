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
import vitapmate.core.Core
import vitapmate.core.ShellListener
import vitapmate.core.ShellView
import vitapmate.core.ShellWatch
import vitapmate.core.shellBoot
import vitapmate.core.AccountStatus
import vitapmate.core.AppPhase
import vitapmate.core.Standing
import vitapmate.core.defaultSettings
import vitapmate.core.Settings as RustSettings

/**
 * What the shell shows of Rust ([ShellView], `shell.rs`): the phase, account, settings, semesters,
 * sync health, Fetch all, activity, unseen changes and the open prompts. Rust pushes every change
 * from one task, in order and coalesced; screens read [view]. Kotlin writes only what Rust can't
 * push: the settings before the core starts ([boot], then each setter's result) and a core that
 * failed to start ([bootFailed]).
 */
object AppStore : ShellListener {
    private val views = MutableStateFlow(shellBoot(defaultSettings()))

    /** The latest view, for collectors. */
    val flow: StateFlow<ShellView> = views.asStateFlow()

    /** The latest view as Compose state, for screens and plain reads. */
    var view by mutableStateOf(views.value)
        private set

    /** Held so the pushes go on for the life of the process. */
    private var watch: ShellWatch? = null

    /** Completed once Rust's first [ShellView] lands (docs, gmail, forwarding, etc.). */
    private val synced = CompletableDeferred<Unit>()

    private val main = Handler(Looper.getMainLooper())

    private fun set(next: ShellView) {
        synchronized(this) { views.value = next }
        // Compose state is written on main only; the post reads the newest view, so a burst lands once.
        if (Looper.myLooper() == Looper.getMainLooper()) view = next else main.post { view = views.value }
    }

    override fun onShell(view: ShellView) {
        set(view)
        synced.complete(Unit)
    }

    /** Waits until Rust has pushed its initial [ShellView]. */
    suspend fun awaitSync() = synced.await()

    /** Follows [core]'s shell. */
    internal fun follow(core: Core) {
        watch = core.watchShell(this)
    }

    /** The settings Kotlin read or wrote itself, shown before Rust's push for them lands. */
    internal fun settings(settings: RustSettings) = synchronized(this) { set(views.value.copy(settings = settings)) }

    /** The shell before the core starts: [settings] as read from disk. */
    internal fun boot(settings: RustSettings) = set(shellBoot(settings))

    /** The core didn't start, so nothing will push. */
    internal fun bootFailed(reason: String) = synchronized(this) { set(views.value.copy(phase = AppPhase.BootFailed(reason))) }
}

/** The signed-in student's username; null signed out. */
val AccountStatus.username: String? get() = (this as? AccountStatus.SignedIn)?.username

/** VTOP rejected the saved password (on this phone or on the server). */
val AccountStatus.rejected: Boolean get() = (this as? AccountStatus.SignedIn)?.standing is Standing.PasswordRejected

/** Signed in as the demo account: what needs a real VTOP session or the server hides. */
val AccountStatus.demo: Boolean get() = (this as? AccountStatus.SignedIn)?.standing == Standing.Demo
