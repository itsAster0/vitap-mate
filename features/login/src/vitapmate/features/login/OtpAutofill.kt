package vitapmate.features.login

import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import vitapmate.domain.AutofillState
import vitapmate.domain.GmailGrant
import vitapmate.data.AppCore
import vitapmate.data.Gmail
import vitapmate.domain.OtpSource
import vitapmate.data.Settings
import vitapmate.observability.Log
import vitapmate.observability.flow

/**
 * One OTP auto-fill at a time: the student picks mail forwarding or Gmail ([Settings.otpSource])
 * in the OTP auto-fill sheet, and only that one fills in the code. Rust's rules
 * ([AutofillState]) and solver (`rust/vtop-ffi/src/otp_autofill.rs`) decide; this mirrors their
 * input for the settings screens and tells the server the method for its saved password.
 */
object OtpAutofill {
    /** Rust's rules over the mirrors: the pick, whether it's set up, background sync. [MailForwarding.load] first. */
    val state: AutofillState
        get() = AutofillState(Settings.otpSource, MailForwarding.usableForAutofill, MailForwarding.readyForSync, Gmail.account != null, Gmail.account?.needsReconnect == true)

    /** Gmail access for the server's saved password while Gmail is in use; null means forwarding. */
    fun serverGrant(): GmailGrant? = Gmail.account?.takeIf { state.inUse() == OtpSource.GMAIL }
        ?.let { GmailGrant(it.refreshToken, it.client.id, it.client.secret, it.deleteAfterReading) }

    /** What the server would need to hear about: the auto-fill in use and Gmail's grant. Holds the token; never log it. */
    internal fun serverKey(): Any? = when (state.inUse()) {
        null -> null
        OtpSource.FORWARDING -> OtpSource.FORWARDING
        OtpSource.GMAIL -> Gmail.account?.let { it.refreshToken to it.deleteAfterReading }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /**
     * Tells the server the auto-fill now in use (Gmail with its grant, or forwarding), so its saved
     * password signs in the same way. Only when the server keeps a password and the pick is set up.
     */
    internal fun tellServer() {
        if (state.inUse() == null) return
        val grant = serverGrant()
        scope.launch {
            try {
                flow("otp_autofill.server") { f ->
                    val sent = AppCore.await().resendServerPassword(f, grant)
                    Log.info("ui.otp_autofill", if (sent) "server told the otp method" else "server keeps no password", f)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Throwable) {
                // Logged by flow(); the server keeps the old method until the next change.
            }
        }
    }
}
