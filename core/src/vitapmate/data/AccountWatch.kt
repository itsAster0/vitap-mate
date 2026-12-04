package vitapmate.data

import androidx.compose.runtime.*
import kotlinx.coroutines.launch
import vitapmate.core.AccountListener
import vitapmate.domain.AccountStatus
import vitapmate.domain.Standing

/**
 * Rust's [AccountStatus] (`Core.watchAccount`): who is signed in, and where their account
 * stands. Screens draw [status]: when VTOP rejected the saved password, Settings shows
 * "Needs attention" and highlights Your account, and a sign-in problem opens the
 * Account page instead of the login screen, so nothing cached is dropped; the demo account
 * hides what needs a real VTOP session or the server. Only Rust changes it.
 */
object AccountWatch : AccountListener {
    /** Rust's status for Compose, moved to the main thread. */
    var status by mutableStateOf<AccountStatus>(AccountStatus.SignedOut)
        private set

    /** The signed-in student's username; null signed out. */
    val username: String? get() = (status as? AccountStatus.SignedIn)?.username

    /** VTOP rejected the saved password (on this phone or on the server). */
    val rejected: Boolean get() = (status as? AccountStatus.SignedIn)?.standing is Standing.PasswordRejected

    /** Signed in as the demo account. */
    val demo: Boolean get() = (status as? AccountStatus.SignedIn)?.standing == Standing.Demo

    override fun changed(status: AccountStatus) {
        AppScope.launch { this@AccountWatch.status = status }
    }
}
