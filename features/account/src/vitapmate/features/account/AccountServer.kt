package vitapmate.features.account

import androidx.compose.foundation.layout.*
import vitapmate.data.AppStore
import vitapmate.data.demo
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Link
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.Unlink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import vitapmate.core.ConsentAsk
import vitapmate.core.LiveTopic
import vitapmate.core.LinkedPhone
import vitapmate.core.RegnoSharing
import vitapmate.core.ServerAccount
import vitapmate.core.ServerAction
import vitapmate.core.ServerLink
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.data.rememberLive
import vitapmate.ui.AppTheme
import vitapmate.ui.GroupItem
import vitapmate.ui.GroupSegment
import vitapmate.ui.ListGroup
import vitapmate.ui.ProblemView
import vitapmate.ui.ServerActions
import vitapmate.ui.ServerCalls
import vitapmate.ui.ServerConfirm
import vitapmate.ui.ServerLoad
import vitapmate.ui.StatusChip
import vitapmate.ui.after
import vitapmate.ui.ago
import vitapmate.ui.neutralTone
import vitapmate.ui.ready
import vitapmate.ui.rememberServerActions

/** Account's server calls, as flows `account.<name>`. */
private val accountCall = ServerCalls("account", "Account")

/**
 * Account's server part (Rust's `server.rs`): whether the registration number is shared, and
 * once it is, the account on the server ([phase], loaded and failing in its own group, so the
 * rest of the page works offline). Hidden for the demo account.
 */
@Stable
internal class AccountServer(private val scope: CoroutineScope, val actions: ServerActions) {
    var sharing by mutableStateOf<RegnoSharing?>(null)
        private set
    var phase by mutableStateOf<ServerLoad<ServerAccount>>(ServerLoad.Loading)
        private set

    val shown get() = !AppStore.view.account.demo && sharing != null
    val shared get() = shown && sharing == RegnoSharing.SHARED
    val linked get() = shared && phase.ready?.link is ServerLink.Linked

    fun readSharing() = scope.launch {
        sharing = orNull { coreFlow("account.regno") { c, f -> c.regnoSharing(f) } }
        if (shared) load() else phase = ServerLoad.Loading
    }

    fun load() = scope.launch {
        if (!shared) return@launch
        phase = phase.after(accountCall("load") { c, f -> c.serverAccount(f) })
    }

    fun retry() {
        phase = ServerLoad.Loading
        load()
    }

    /** After a confirmed change: a deleted account stops sharing, anything else reads again. */
    fun done(confirm: ServerConfirm) {
        if (confirm.name == "delete") {
            readSharing()
        } else {
            load()
        }
    }

    /** The header's chip: linked to the server or not, once loaded. */
    @Composable
    fun chip(): (@Composable () -> Unit)? {
        val account = phase.ready?.takeIf { shared } ?: return null
        return {
            when (account.link) {
                is ServerLink.Linked -> StatusChip("Linked", AppTheme.tones.success, Modifier.testTag("account.server_chip"))
                ServerLink.Unlinked -> StatusChip("Not linked", neutralTone, Modifier.testTag("account.server_chip"))
            }
        }
    }
}

@Composable
internal fun rememberAccountServer(): AccountServer {
    val scope = rememberCoroutineScope()
    val actions = rememberServerActions(accountCall)
    val server = remember(scope, actions) { AccountServer(scope, actions) }
    // Read again after each "Share your registration number?" sheet.
    val sheetOpen = AppStore.view.consent is ConsentAsk.Regno
    LaunchedEffect(sheetOpen) { if (!sheetOpen) server.readSharing() }
    val change by rememberLive(LiveTopic.ACCOUNT, server.phase is ServerLoad.Ready)
    LaunchedEffect(change) { if (change > 0) server.load() }
    return server
}

/** The server groups: sharing, the link, linked phones and deleting the account. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
internal fun LazyListScope.accountServer(server: AccountServer) {
    val sharing = server.sharing ?: return
    if (!server.shown) return
    item {
        ListGroup("Vitap Mate account", footer = "Syncs your connected apps, OTP auto-fill and notifications across devices.") {
            RegnoSharingSetting(sharing) { server.readSharing() }
            if (server.shared) when (val phase = server.phase) {
                ServerLoad.Loading -> GroupSegment(Modifier.testTag("account.server.loading")) {
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                        LoadingIndicator(Modifier.size(32.dp))
                        Text("Loading account details…", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                is ServerLoad.Failed -> GroupSegment { ProblemView(phase.problem, onRetry = server::retry, Modifier.fillMaxWidth()) }
                is ServerLoad.Ready -> ServerLinkRow(phase.value)
            }
        }
    }
    val account = server.phase.ready?.takeIf { server.shared } ?: return
    val link = account.link
    if (link is ServerLink.Linked && link.phones.isNotEmpty()) item {
        ListGroup("Linked devices", footer = "Linked devices can approve sign-ins for connected apps. Removing a device unlinks it until you verify it again.") {
            link.phones.forEach { phone -> PhoneRow(phone, server.actions) }
        }
    }
    item {
        ListGroup(null) {
            GroupItem(
                "Delete synced data",
                "account.server.delete",
                Lucide.Trash2,
                "Removes connected apps, linked devices, saved sign-ins, history and your OTP address",
                enabled = !server.actions.busy,
                tone = AppTheme.tones.danger,
                onClick = {
                    server.actions.ask(
                        ServerConfirm(
                            "Delete your synced account?",
                            "This permanently deletes your cloud data: connected apps stop working, linked devices are removed, and any saved VTOP password, sign-in history and OTP address are erased. " +
                                "Sharing your registration number will also turn off. Your offline data on this phone stays.",
                            "Delete",
                            "delete",
                            "Your synced account has been deleted.",
                        ) { c, f -> c.serverAction(f, ServerAction.DeleteAccount); true },
                    )
                },
            )
        }
    }
}

/** Linked or not, since when, and a password VTOP rejected on the server. */
@Composable
private fun ServerLinkRow(account: ServerAccount) {
    val since = account.createdAt?.let { " since ${ago(it)}" }.orEmpty()
    when (account.link) {
        is ServerLink.Linked -> GroupItem("Linked", "account.server.link", Lucide.Link, "${account.registrationNumber}$since")
        ServerLink.Unlinked -> GroupItem(
            "This phone isn't linked",
            "account.server.link",
            Lucide.Unlink,
            "This phone will link automatically when you use Connected apps or OTP auto-fill",
        )
    }
    account.credentialsRejectedAt?.let {
        GroupItem("VTOP didn't accept your saved offline password", "account.server.rejected", Lucide.TriangleAlert, ago(it), tone = AppTheme.tones.warning)
    }
}

@Composable
private fun PhoneRow(phone: LinkedPhone, actions: ServerActions) {
    val dates = "seen ${ago(phone.seenAt)} · added ${ago(phone.addedAt)}"
    GroupItem(
        phone.label ?: "Phone",
        "account.phone.${phone.id}",
        Lucide.Smartphone,
        if (phone.thisPhone) null else dates,
        below = if (!phone.thisPhone) null else {
            {
                Row(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    StatusChip("This phone", AppTheme.tones.accentTone, solid = true)
                    Text(dates, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        },
        trailing = if (phone.thisPhone) null else {
            {
                IconButton(
                    {
                        actions.ask(
                            ServerConfirm(
                                "Remove ${phone.label ?: "this phone"}?",
                                "This device will be unlinked and will stop receiving sign-in requests and OTPs. Connected apps set up on it will need to be moved to another phone.",
                                "Remove",
                                "remove_phone",
                                "It is no longer linked.",
                            ) { c, f -> c.serverAction(f, ServerAction.RemovePhone(phone.id)); true },
                        )
                    },
                    Modifier.testTag("account.phone.${phone.id}.remove"),
                    enabled = !actions.busy,
                ) { Icon(Lucide.Trash2, "Remove") }
            }
        },
    )
}
