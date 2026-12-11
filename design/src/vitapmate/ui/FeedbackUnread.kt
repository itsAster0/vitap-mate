package vitapmate.ui

import androidx.compose.runtime.*
import vitapmate.core.LiveTopic
import vitapmate.data.AppStore
import vitapmate.data.accountVersion
import vitapmate.data.coreFlow
import vitapmate.data.demo
import vitapmate.data.orNull
import vitapmate.data.rememberLive
import vitapmate.data.username

private data class FeedbackOwner(val username: String?, val version: Int)

private val currentOwner get() = FeedbackOwner(AppStore.view.account.username, accountVersion)

/**
 * How many feedback threads have a reply the student hasn't read, shared by More, Settings and the
 * Feedback screen. A count belongs to the account it was read for: after a switch it is 0 again.
 */
object FeedbackUnread {
    private var unread by mutableIntStateOf(0)
    private var owner by mutableStateOf<FeedbackOwner?>(null)
    private var loadedFor by mutableStateOf<FeedbackOwner?>(null)

    val count: Int get() = if (owner == currentOwner) unread else 0

    /** The Feedback screen has loaded, so the account is proved: a badge that couldn't follow it now can. */
    internal val loaded: Boolean get() = loadedFor == currentOwner

    fun update(unread: Int) {
        peeked(unread)
        loadedFor = owner
    }

    fun clear() {
        unread = 0
    }

    internal fun peeked(unread: Int) {
        owner = currentOwner
        this.unread = unread
    }
}

/**
 * [FeedbackUnread]'s count, followed live while on screen. Never asks to share the registration
 * number and shows no error: offline, the last count stays.
 */
@Composable
fun rememberFeedbackUnread(): Int {
    val view = AppStore.view
    if (view.account.demo || !view.features.serverConfigured) return 0
    key(currentOwner) {
        val before = remember { FeedbackUnread.loaded }
        val change by rememberLive(LiveTopic.FEEDBACK, FeedbackUnread.loaded && !before)
        LaunchedEffect(change) {
            if (change > 0) orNull { coreFlow("feedback.unread") { c, f -> c.feedbackUnreadPeek(f) } }?.let { FeedbackUnread.peeked(it.toInt()) }
        }
    }
    return FeedbackUnread.count
}
