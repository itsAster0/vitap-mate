package vitapmate.data

import android.content.Context
import androidx.compose.runtime.*
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.Core
import vitapmate.core.GmailAccount
import vitapmate.core.OtpSource
import vitapmate.core.SettingChange
import vitapmate.core.GmailClient
import vitapmate.core.GmailError as CoreGmailException
import vitapmate.core.SyncResume
import vitapmate.core.gmailParseClient
import vitapmate.core.vtopOtpSender
import vitapmate.observability.Log
import vitapmate.observability.flow

/**
 * Thin Kotlin wrapper over Rust's Gmail BYOK OTP implementation (`gmail.rs`): keeps the Compose
 * mirror of [account] and wraps [connect] in [SignInService] so Android keeps the loopback
 * redirect alive while the student signs in in the browser.
 */
object Gmail {
    val SENDER: String get() = vtopOtpSender()
    private const val CLIENT_SUFFIX = ".apps.googleusercontent.com"

    /** A Desktop-app OAuth client from Google Cloud's JSON. No `toString`: it holds the secret. */
    class Client(internal val raw: GmailClient) {
        val id: String get() = raw.id
        val secret: String? get() = raw.secret
        val project: String get() = raw.project

        /** `123456…abcd.apps.googleusercontent.com`, for showing. */
        val shortId: String
            get() = id.removeSuffix(CLIENT_SUFFIX).let { if (it.length <= 10) it else "${it.take(6)}…${it.takeLast(4)}" } + CLIENT_SUFFIX
    }

    /** The connected account. No `toString`: it holds the tokens. */
    class Account(private val raw: GmailAccount) {
        val email: String get() = raw.email
        val client: Client = Client(raw.client)
        val refreshToken: String get() = raw.refreshToken
        val deleteAfterReading: Boolean get() = raw.deleteAfterReading
        val grantEndsAtMs: Long get() = raw.grantEndsAtMs
        val ended: Boolean get() = raw.ended

        /** The grant ended, or its end had passed when Rust read it. */
        val needsReconnect: Boolean get() = raw.needsReconnect

        /** Days until the grant ends (0 on the last day), or null when it doesn't end. */
        val daysLeft: Long? get() = raw.daysLeft
    }

    /** What went wrong: [message] for the student, [id] stable, for logs. */
    class GmailException(val id: String, message: String, cause: Throwable? = null) : Exception(message, cause)

    /** The connected account, or null. Compose mirror of Rust's saved account. */
    var account by mutableStateOf<Account?>(null)
        private set

    /** Rust disconnected the account with the last student's things. */
    internal fun forgotten() {
        account = null
    }

    private lateinit var app: Context
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** Call once at start so [connect] can start [SignInService]. */
    fun init(context: Context) {
        app = context.applicationContext
    }

    /** Reads the saved account from Rust (`SecretPort`); again after OTP auto-fill found Google refusing. */
    fun load(core: Core, flow: String) {
        account = core.gmailAccount(flow)?.let(::Account)
    }

    /** The client in Google Cloud's JSON ([bytes]), or a [GmailException] saying what's wrong. */
    fun parseClient(bytes: ByteArray): Client = mapErrors { Client(gmailParseClient(bytes)) }

    /**
     * Signs in with [client] in the browser (Rust opens the URL through `SystemPort` and runs the
     * loopback listener + PKCE exchange), wrapped in [SignInService].
     */
    suspend fun connect(client: Client, regno: String, flow: String): Account = withContext(Dispatchers.IO) {
        SignInService.start(app)
        try {
            val saved = mapErrors { AppCore.await().gmailConnect(flow, client.raw, regno) }
            Account(saved).also {
                account = it
                Settings.set(SettingChange.OtpSource(OtpSource.GMAIL))
                AppCore.await().syncHealthResumeIf(flow, SyncResume.GMAIL)
            }
        } finally {
            SignInService.stop(app)
        }
    }

    /** Forgets the account and revokes its grant (best effort). */
    suspend fun disconnect(flow: String) = withContext(Dispatchers.IO) {
        account = null
        AppCore.await().gmailDisconnect(flow)
    }

    /** Updates whether OTP mails are trashed after reading, persisted by Rust. */
    fun setDeleteAfterReading(on: Boolean) {
        scope.launch {
            runCatching {
                flow("gmail.delete_after") { f ->
                    account = AppCore.await().gmailSetDeleteAfterReading(f, on)?.let(::Account)
                }
            }.onFailure { Log.warn("core.gmail", "save failed: ${it::class.simpleName}") }
        }
    }

    private inline fun <T> mapErrors(block: () -> T): T = try {
        block()
    } catch (e: CoreGmailException) {
        val (id, reason) = e.idAndReason()
        throw GmailException(id, reason, e)
    }

    private fun CoreGmailException.idAndReason(): Pair<String, String> = when (this) {
        is CoreGmailException.Unreachable -> "unreachable" to reason
        is CoreGmailException.Offline -> "offline" to reason
        is CoreGmailException.BadFile -> "bad_file" to reason
        is CoreGmailException.BadJson -> "bad_json" to reason
        is CoreGmailException.WrongClientType -> "wrong_client_type" to reason
        is CoreGmailException.BadClientId -> "bad_client_id" to reason
        is CoreGmailException.NoTokens -> "no_tokens" to reason
        is CoreGmailException.NoScope -> "no_scope" to reason
        is CoreGmailException.NoEmail -> "no_email" to reason
        is CoreGmailException.WrongAccount -> "wrong_account" to reason
        is CoreGmailException.GmailOff -> "gmail_off" to reason
        is CoreGmailException.NotConnected -> "not_connected" to reason
        is CoreGmailException.SignInRefused -> code to reason
        is CoreGmailException.BadState -> "bad_state" to reason
        is CoreGmailException.Timeout -> "timeout" to reason
        is CoreGmailException.Unauthorized -> "unauthorized" to reason
        is CoreGmailException.Forbidden -> "forbidden" to reason
        is CoreGmailException.InvalidGrant -> "invalid_grant" to reason
        is CoreGmailException.InvalidClient -> "invalid_client" to reason
        is CoreGmailException.Http -> "http_$status" to reason
        is CoreGmailException.Ended -> "ended" to reason
    }
}
