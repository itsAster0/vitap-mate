package vitapmate

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicBoolean
import vitapmate.core.HandoverAsker
import vitapmate.core.HandoverEffect
import vitapmate.core.HandoverEvent
import vitapmate.core.HandoverStatus
import vitapmate.core.KeyKind
import vitapmate.data.Consent
import vitapmate.core.LiveTopic
import vitapmate.data.AppCore
import vitapmate.data.offMain
import vitapmate.data.orNull
import vitapmate.data.AppScope
import vitapmate.data.Foreground
import vitapmate.data.Live
import vitapmate.data.Settings
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.core.TunableKey
import vitapmate.data.problemOf
import vitapmate.data.toasts
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.FEEDBACK
import vitapmate.ui.SETTINGS
import vitapmate.ui.canNotify
import vitapmate.ui.showToast

/**
 * FCM: a new token goes to the server with this phone's device; a `vtop_cookie_request` goes to
 * Rust ([Push.handover]: notifying off screen, answering on screen alongside [Push.follow]); a
 * `credentials_rejected` flags the account and notifies ([Push.rejected]); a `feedback_reply`
 * is a toast on screen and a notification off it ([Push.replied]); a `notification` (or
 * `admin_ping` / FCM notification payload) posts on the general channel and toasts on screen
 * ([Push.notifyMessage]); other messages are only logged. Tokens and message contents are never
 * logged. Log src `push`.
 */
class PushService : FirebaseMessagingService() {
    override fun onCreate() {
        Push.ensureFirebase(applicationContext)
        Push.ensureGeneralChannel(applicationContext)
        super.onCreate()
    }

    // Deprecated in firebase-messaging 26 for register()/onRegistered, but that doesn't hand
    // back the token on later starts; these still work.
    @Deprecated("FCM 26")
    @Suppress("DEPRECATION")
    override fun onNewToken(token: String) = Push.send(token)

    override fun onMessageReceived(message: RemoteMessage) {
        val data = message.data
        val kind = data["kind"] ?: "-"
        if (kind == "credentials_rejected") {
            // FCM keeps the process for this call only, and Push.rejected waits for the core.
            AppCore.start(applicationContext)
            runBlocking { flow("push.credentials_rejected") { f -> Push.rejected(applicationContext, f) } }
            return
        }
        if (kind == "feedback_reply") {
            runBlocking { flow("push.feedback_reply") { f -> Push.replied(applicationContext, f, data) } }
            return
        }
        if (kind == "notification" || kind == "admin_ping" || message.notification != null) {
            runBlocking { flow("push.notification") { f -> Push.notifyMessage(applicationContext, f, data, message.notification) } }
            return
        }
        if (kind != "vtop_cookie_request") {
            AppScope.launch { flow("push.message") { f -> Log.info("push", "message", f, mapOf("kind" to kind)) } }
            return
        }
        if (Foreground.shown) {
            // Don't drop FCM while on screen: Push.follow may be in backoff or the app may
            // background before the live query delivers it.
            AppScope.launch { Push.handover(applicationContext, HandoverEvent.Pushed(data, foreground = true)) }
            return
        }
        // FCM keeps the process for this call only, so it runs here (a binder thread).
        Settings.load(applicationContext)
        AppCore.start(applicationContext)
        runBlocking { Push.handover(applicationContext, HandoverEvent.Pushed(data, foreground = false)) }
    }
}

object Push {
    private val firebaseReady = AtomicBoolean(false)
    private val tokenStarted = AtomicBoolean(false)

    internal fun ensureFirebase(context: Context): Boolean {
        if (firebaseReady.get()) return true
        return runCatching {
            val app = context.applicationContext
            val ready = FirebaseApp.getApps(app).isNotEmpty() || FirebaseApp.initializeApp(app) != null
            if (ready) firebaseReady.set(true)
            ready
        }.getOrElse {
            Log.warn("push", "no firebase: ${it::class.simpleName}")
            false
        }
    }

    /** Sends the current token once a server identity exists (FCM may not call [PushService.onNewToken] again). */
    @Suppress("DEPRECATION")
    fun start(context: Context) {
        if (!tokenStarted.compareAndSet(false, true)) return
        if (!ensureFirebase(context)) {
            tokenStarted.set(false)
            return
        }
        runCatching { FirebaseMessaging.getInstance().token.addOnSuccessListener { send(it) } }
            .onFailure {
                tokenStarted.set(false)
                Log.warn("push", "no firebase: ${it::class.simpleName}")
            }
    }

    /**
     * Tells Rust of a connected app's session request (FCM, `sessions:pending`, a notification
     * tap) or the app coming on screen, and does what it says: post or take down a notification,
     * or answer within [TunableKey.SESSION_ANSWER] plus [TunableKey.COOKIE_ASK]. Flow
     * `push.session_request`; no cookies in the log.
     */
    suspend fun handover(context: Context, event: HandoverEvent) {
        val app = context.applicationContext
        flow("push.session_request") { f ->
            val effects = attempt { withContext(Dispatchers.IO) { AppCore.await().handover(f, event) } }.getOrDefault(emptyList())
            for (effect in effects) when (effect) {
                is HandoverEffect.Notify -> offMain("push", "notify", f) { asked(app, effect.requestId, effect.notificationId, effect.expiresAt, effect.timeoutMs, effect.asker) }
                is HandoverEffect.Cancel -> offMain("push", "cancel", f) { NotificationManagerCompat.from(app).cancel(effect.notificationId) }
                is HandoverEffect.Answer -> AppScope.launch { answer(effect.requestId, effect.attempt) }
            }
        }
    }

    fun onForeground(context: Context) {
        AppScope.launch { handover(context, HandoverEvent.Shown) }
    }

    private suspend fun answer(requestId: String, attemptId: ULong) =
        flow("push.session_request") { f ->
            val limit = Settings.current.tunable(TunableKey.SESSION_ANSWER) + Settings.current.tunable(TunableKey.COOKIE_ASK)
            val result = attempt { withContext(Dispatchers.IO) { AppCore.await().answerHandover(f, requestId, attemptId, limit.toUInt()) } }
            Log.info("push", "session request", f, mapOf("answered" to "${result.isSuccess}", "error" to (result.exceptionOrNull()?.let { it::class.simpleName } ?: "-")))
            // On screen, say so: the app waiting on it only times out.
            result.exceptionOrNull()?.let { e ->
                val problem = problemOf(e, f)
                if (Foreground.shown && problem.toasts) showToast("Couldn't sign in connected app", problem.message)
            }
        }

    private const val ASKED = "connected_apps"
    private const val REJECTED = "account"
    private const val REPLIES = "feedback"
    private const val GENERAL = "general"
    private const val ASKED_TIMEOUT_MS = 60_000L
    private const val SENT_TIMEOUT_MS = 10_000L
    private const val SENDING_BASE = 0x5000_0000
    private const val SENDING_MASK = 0x0fff_ffff
    private const val GENERAL_BASE = 0x6000_0000
    private const val GENERAL_MASK = 0x0fff_ffff
    private const val FOLLOW_RETRY_MS = 30_000L
    private const val FOLLOW_RETRY_MAX_MS = 5 * 60_000L

    /**
     * Answers each session request waiting on this phone as the server lists it
     * (`sessions:pending`, live) while the app runs; FCM only wakes an app that isn't. Flow
     * `push.pending` per change. Without a server identity (none until the student shares their
     * registration number and the phone proves who they are) the watch can't follow, so it waits
     * for Rust to say one came. A watch that ends anyway is tried again with back-off. Flow
     * `push.follow` while on screen.
     */
    suspend fun follow(context: Context): Nothing = Foreground.shownFlow.collectLatest { shown ->
        // Off screen, FCM brings requests and the socket may close.
        if (!shown) return@collectLatest
        handover(context, HandoverEvent.Shown)
        flow("push.follow") { f ->
            var wait = FOLLOW_RETRY_MS
            while (true) {
                // No core, no identity ever: nothing to follow until the app leaves the screen.
                if (attempt { AppCore.await().waitServerIdentity(f) }.isFailure) awaitCancellation()
                offMain("push", "start", f) { start(context) }
                var followed = false
                Live.changes(LiveTopic.SESSION_REQUESTS).collect {
                    followed = true
                    val pending = attempt { coreFlow("push.pending") { c, id -> c.pendingSessionRequests(id) } }.getOrDefault(emptyList())
                    for (request in pending) handover(context, HandoverEvent.Listed(request.requestId, request.expiresAt, Foreground.shown, request.asker))
                }
                wait = if (followed) FOLLOW_RETRY_MS else (wait * 2).coerceAtMost(FOLLOW_RETRY_MAX_MS)
                delay(wait)
            }
        }
    }

    internal suspend fun rejected(context: Context, flow: String) {
        // Kept with the account by Rust, so Settings still flags it after a restart.
        orNull { withContext(Dispatchers.IO) { AppCore.await().passwordRejectedOnServer(flow) } }
        Log.info("push", "credentials rejected", flow, mapOf("notified" to "${canNotify(context)}"))
        if (canNotify(context)) offMain("push", "rejected notification", flow) { notifyRejected(context) }
    }

    private fun notifyRejected(context: Context) {
        context.getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel(REJECTED, "Account", NotificationManager.IMPORTANCE_DEFAULT).apply { description = "When VTOP rejects your saved password" })
        val open = PendingIntent.getActivity(
            context, REJECTED.hashCode(),
            Intent(context, MainActivity::class.java).putExtra(MainActivity.OPEN, SETTINGS)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = NotificationCompat.Builder(context, REJECTED)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("VTOP rejected your saved password")
            .setContentText("Tap to update it in Settings → Account")
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        NotificationManagerCompat.from(context).notify(REJECTED.hashCode(), n)
    }

    /** The developer answered the student's feedback. The reply's text is shown, never logged. */
    internal suspend fun replied(context: Context, flow: String, data: Map<String, String>) {
        val preview = data["preview"].orEmpty().ifBlank { "You have a new reply" }
        val shown = Foreground.shown
        val notify = !shown && canNotify(context)
        Log.info("push", "message", flow, mapOf("kind" to "feedback_reply", "notified" to "$notify"))
        if (shown) showToast("Feedback reply", preview)
        if (notify) {
            val title = data["title"].orEmpty().ifBlank { "Vitap Mate Feedback" }
            offMain("push", "feedback notification", flow) { notifyReplied(context, title, preview, data["shortId"].orEmpty()) }
        }
    }

    private fun notifyReplied(context: Context, title: String, preview: String, shortId: String) {
        context.getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel(REPLIES, "Feedback", NotificationManager.IMPORTANCE_DEFAULT).apply { description = "Replies to your feedback" })
        val open = PendingIntent.getActivity(
            context, REPLIES.hashCode(),
            Intent(context, MainActivity::class.java).putExtra(MainActivity.OPEN, FEEDBACK)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = NotificationCompat.Builder(context, REPLIES)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(preview)
            .setStyle(NotificationCompat.BigTextStyle().bigText(preview))
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
        // Tagged by thread: a newer reply replaces that thread's notification only.
        NotificationManagerCompat.from(context).notify(shortId, REPLIES.hashCode(), n)
    }

    internal fun ensureGeneralChannel(context: Context) {
        context.getSystemService(NotificationManager::class.java)
            .createNotificationChannel(
                NotificationChannel(GENERAL, "Announcements", NotificationManager.IMPORTANCE_DEFAULT).apply {
                    description = "General notifications and announcements from Vitap Mate"
                },
            )
    }

    /** A general or admin push notification. Message text is shown, never logged. */
    internal suspend fun notifyMessage(
        context: Context,
        flow: String,
        data: Map<String, String>,
        remote: RemoteMessage.Notification?,
    ) {
        val title = data["title"].orEmpty().ifBlank { remote?.title.orEmpty() }.ifBlank { "Vitap Mate" }
        val body = data["body"].orEmpty().ifBlank { remote?.body.orEmpty() }.ifBlank { "Test push notification" }
        val open = data["open"].orEmpty().trim().ifBlank { null }
        val tag = data["tag"].orEmpty().trim().ifBlank { remote?.tag.orEmpty().trim() }.ifBlank { null }
        val shown = Foreground.shown
        val notify = canNotify(context)
        Log.info(
            "push",
            "message",
            flow,
            mapOf("kind" to (data["kind"] ?: "notification"), "notified" to "$notify", "foreground" to "$shown"),
        )
        if (shown) showToast(title, body)
        if (notify) {
            offMain("push", "general notification", flow) {
                showGeneralNotification(context, title, body, open, tag, data["at"].orEmpty())
            }
        }
    }

    private fun showGeneralNotification(
        context: Context,
        title: String,
        body: String,
        open: String?,
        tag: String?,
        at: String,
    ) {
        ensureGeneralChannel(context)
        val id = if (tag != null) {
            GENERAL.hashCode()
        } else {
            GENERAL_BASE or (((at.hashCode() * 31 + title.hashCode()) xor System.nanoTime().toInt()) and GENERAL_MASK)
        }
        val intent = Intent(context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            .apply { if (open != null) putExtra(MainActivity.OPEN, open) }
        val pending = PendingIntent.getActivity(
            context,
            id,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = NotificationCompat.Builder(context, GENERAL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(pending)
            .setAutoCancel(true)
            .build()
        if (tag != null) {
            NotificationManagerCompat.from(context).notify(tag, GENERAL.hashCode(), n)
        } else {
            NotificationManagerCompat.from(context).notify(id, n)
        }
    }

    private val watching = AtomicBoolean(false)

    fun watchHandovers(context: Context) {
        if (!watching.compareAndSet(false, true)) return
        val app = context.applicationContext
        AppScope.launch {
            val approved = mutableMapOf<String, HandoverAsker?>()
            Consent.handoverStatuses.collect { (requestId, status) ->
                if (status is HandoverStatus.Fetching) approved[requestId] = status.asker
                if (requestId !in approved) return@collect
                val who = approved[requestId]?.keyLabel ?: "A connected app"
                if (status !is HandoverStatus.Fetching) approved.remove(requestId)
                offMain("push", "sending notification") { sending(app, requestId, who, status) }
            }
        }
    }

    private fun sending(context: Context, requestId: String, who: String, status: HandoverStatus) {
        if (!canNotify(context)) return
        connectedAppsChannel(context)
        val id = SENDING_BASE or (requestId.hashCode() and SENDING_MASK)
        val open = PendingIntent.getActivity(
            context, id,
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = NotificationCompat.Builder(context, ASKED)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentIntent(open)
            .setOnlyAlertOnce(true)
        when (status) {
            is HandoverStatus.Fetching -> n.setContentTitle("Signing in $who")
                .setContentText("Finishing sign-in on VTOP…")
                .setOngoing(true)
                .setSilent(true)
                .setProgress(0, 0, true)
                .setTimeoutAfter(ASKED_TIMEOUT_MS * 2)
            is HandoverStatus.Sent -> n.setContentTitle("$who is signed in")
                .setContentText("Approved from this phone")
                .setSilent(true)
                .setAutoCancel(true)
                .setTimeoutAfter(SENT_TIMEOUT_MS)
            is HandoverStatus.Failed -> n.setContentTitle("Couldn't sign in $who")
                .setContentText(status.reason)
                .setAutoCancel(true)
        }
        NotificationManagerCompat.from(context).notify(id, n.build())
    }

    private fun canNotify(context: Context) = context.canNotify()

    private fun connectedAppsChannel(context: Context) = context.getSystemService(NotificationManager::class.java)
        .createNotificationChannel(NotificationChannel(ASKED, "Connected apps", NotificationManager.IMPORTANCE_HIGH).apply { description = "When a browser extension or AI app asks to sign in to VTOP" })

    private fun asked(context: Context, requestId: String, notificationId: Int, expiresAtMs: Long, timeoutMs: Long, asker: HandoverAsker?) {
        if (!canNotify(context)) return
        connectedAppsChannel(context)
        val open = PendingIntent.getActivity(
            context, notificationId,
            Intent(context, MainActivity::class.java).putExtra(MainActivity.OPEN, MainActivity.OPEN_SESSION_REQUEST)
                .putExtra(MainActivity.ITEM, requestId)
                .putExtra(MainActivity.EXPIRES_AT, expiresAtMs)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = NotificationCompat.Builder(context, ASKED)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(asker?.let { "${it.keyLabel} wants to sign in" } ?: "An app wants to sign in to VTOP")
            .setContentText(
                when {
                    asker?.ip != null -> "From ${asker.ip!!.address}${if (asker.ip!!.seen) "" else " (new network)"} · Tap to review"
                    asker?.via == KeyKind.MCP -> "An AI app · Tap to review"
                    else -> "Tap to review"
                },
            )
            .setContentIntent(open)
            .setTimeoutAfter(timeoutMs)
            .setAutoCancel(true)
            .build()
        NotificationManagerCompat.from(context).notify(notificationId, n)
    }

    internal fun send(token: String) {
        AppScope.launch {
            flow("push.token") { f ->
                val result = attempt { withContext(Dispatchers.IO) { AppCore.await().setPushToken(f, token) } }
                Log.info("push", "token", f, mapOf("sent" to "${result.isSuccess}"))
            }
        }
    }
}
