package vitapmate.features.account

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.CalendarRange
import com.composables.icons.lucide.Cookie
import com.composables.icons.lucide.Database
import com.composables.icons.lucide.History
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Zap
import vitapmate.core.ConnectedApps
import vitapmate.core.CookieKind
import vitapmate.core.ServerAction
import vitapmate.core.ServerSession
import vitapmate.core.ServerStorage
import vitapmate.core.SessionSource
import vitapmate.core.SettingChange
import vitapmate.core.VaultOptions
import vitapmate.data.Settings
import vitapmate.ui.Chevron
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.GroupItem
import vitapmate.ui.GroupSegment
import vitapmate.ui.ItemSwitch
import vitapmate.ui.ListGroup
import vitapmate.ui.OtpAutofill
import vitapmate.ui.ServerActions
import vitapmate.ui.ServerConfirm
import vitapmate.ui.ago

private val PHONE_WAITS = listOf(10u, 20u, 45u)
private val VAULT_TTLS = listOf<Long?>(86_400, 172_800, null)

/**
 * Connected apps' "Session handover" (Rust's [ServerStorage]): asking before the cookie goes,
 * and what the server stores for offline use (off by default): the cached session with Clear,
 * then a saved password and how the server uses it. Each change goes through [actions] (the
 * screen reads again after it); [reload] after an option.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SessionHandover(apps: ConnectedApps, actions: ServerActions, reload: () -> Unit) {
    val storage = apps.storage
    val on = storage !is ServerStorage.Off
    val session = when (storage) {
        ServerStorage.Off -> ServerSession.None
        is ServerStorage.SessionOnly -> storage.session
        is ServerStorage.OfflineSignIn -> storage.session
    }
    val vault = storage as? ServerStorage.OfflineSignIn
    val setStorage = { enabled: Boolean ->
        actions.ask(
            if (enabled) {
                ServerConfirm(
                    "Keep connected apps signed in offline?",
                    "Saves an encrypted copy of your VTOP sign-in for up to a week so connected apps still work when your phone is off or offline. Turn this off anytime to delete it.",
                    "Turn on",
                    "storage_on",
                    "Offline sign-in turned on.",
                    danger = false,
                ) { c, f -> c.serverAction(f, ServerAction.SetStorage(true)); true }
            } else {
                ServerConfirm(
                    "Turn off offline access?",
                    "Deletes your saved VTOP sign-in${if (vault != null) " and password" else ""}. Connected apps will only work when your phone can approve them.",
                    "Turn off",
                    "storage_off",
                    "Offline sign-in data deleted.",
                ) { c, f -> c.serverAction(f, ServerAction.SetStorage(false)); true }
            },
        )
    }
    val setPassword = { save: Boolean ->
        actions.ask(
            if (save) {
                val gmail = OtpAutofill.serverGrant()
                ServerConfirm(
                    "Save password for offline sign-in?",
                    "Saves an encrypted copy of your VTOP password so connected apps can sign in even when your phone is off, using OTPs from your " +
                        (if (gmail != null) "Gmail" else "OTP address") + ". You can remove it anytime.",
                    "Save",
                    "save_password",
                    "Password saved for offline sign-in.",
                    danger = false,
                ) { c, f -> c.serverAction(f, ServerAction.SavePassword(gmail)); true }
            } else {
                ServerConfirm(
                    "Remove saved password?",
                    "Deletes your encrypted VTOP password${if (vault?.vault?.gmail == true) " and Gmail access" else ""} from Vitap Mate. Connected apps will only work while your phone can approve them or your current sign-in lasts.",
                    "Remove",
                    "forget_password",
                    "Saved password removed.",
                ) { c, f -> c.serverAction(f, ServerAction.ForgetPassword); true }
            },
        )
    }

    ListGroup(
        "Sign-in & offline access",
        footer = "Connected apps ask this phone whenever they need to sign in to VTOP. Anything stored for offline use is encrypted and used only to sign in for you.",
    ) {
        CookieAskSetting(CookieKind.HANDOVER, "Ask before signing in connected apps", "connected_apps.ask_cookie")
        GroupItem(
            "Keep signed in for offline use",
            "connected_apps.storage",
            Lucide.Database,
            if (on) "Connected apps work while your phone is off" else "Off — nothing is saved on our servers",
            enabled = !actions.busy,
            onClick = { setStorage(!on) },
            trailing = { ItemSwitch(on, { setStorage(it) }, enabled = !actions.busy) },
            on = on,
        )
        // From before storage was a choice: a saved password kept it on.
        if (vault != null && !Settings.current.storageNoteSeen) GroupItem(
            "Storage stayed on",
            "connected_apps.storage_note",
            Lucide.Info,
            "You saved your password on the server before, so it keeps storing for you. Turn storage off to delete both.",
            trailing = { TextButton({ Settings.set(SettingChange.StorageNoteSeen(true)) }, Modifier.testTag("connected_apps.storage_note.ok")) { Text("Got it") } },
        )
        if (on) {
            GroupItem(
                "Saved sign-in",
                "connected_apps.session",
                Lucide.Cookie,
                sessionText(session),
                trailing = {
                    TextButton(
                        {
                            actions.ask(
                                ServerConfirm(
                                    "Clear saved sign-in?",
                                    "Connected apps will sign in fresh the next time they connect.",
                                    "Clear",
                                    "clear_session",
                                    "Saved sign-in cleared.",
                                ) { c, f -> c.serverAction(f, ServerAction.ClearSession); true },
                            )
                        },
                        Modifier.testTag("connected_apps.session.clear"),
                        enabled = session is ServerSession.Saved && !actions.busy,
                    ) { Text("Clear") }
                },
            )
            GroupItem(
                "Save password for offline sign-in",
                "connected_apps.password",
                Lucide.Lock,
                vault?.let { passwordText(it) } ?: "The server signs in by itself when no phone answers",
                enabled = !actions.busy,
                onClick = { setPassword(vault == null) },
                trailing = { ItemSwitch(vault != null, { setPassword(it) }, enabled = !actions.busy) },
                on = vault != null,
            )
        }
        if (vault != null) {
            val o = vault.options
            val set = { options: VaultOptions -> actions.run("options", null, { c, f -> c.serverAction(f, ServerAction.SetVaultOptions(options)); true }, reload) }
            GroupItem(
                "Sign in automatically",
                "connected_apps.always_vault",
                Lucide.Zap,
                if (o.alwaysUseVault) "Use your saved password without pinging your phone first" else "Ask this phone first before using your saved password",
                enabled = !actions.busy,
                onClick = { set(o.copy(alwaysUseVault = !o.alwaysUseVault)) },
                trailing = { ItemSwitch(o.alwaysUseVault, { set(o.copy(alwaysUseVault = it)) }, enabled = !actions.busy) },
                on = o.alwaysUseVault,
            )
            GroupSegment(Modifier.testTag("connected_apps.vault_choices")) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!o.alwaysUseVault) {
                        Label("Wait for the phone before signing in")
                        ConnectedChoice(PHONE_WAITS, o.phoneWaitSecs, { if (!actions.busy) set(o.copy(phoneWaitSecs = it)) }, tag = "connected_apps.phone_wait", key = { "$it" }, label = { "$it s" })
                    }
                    Label("Keep saved password for")
                    ConnectedChoice(VAULT_TTLS, o.vaultTtlSecs, { if (!actions.busy) set(o.copy(vaultTtlSecs = it)) }, tag = "connected_apps.vault_ttl", key = { "${it ?: "rejected"}" }, label = { ttlText(it) })
                }
            }
        }
    }
}

/** The semester connected apps read, and the recent sign-ins ([onSignIns] opens them). */
@Composable
internal fun HandoverDetails(apps: ConnectedApps, onSignIns: () -> Unit) {
    ListGroup("Details") {
        GroupItem(
            "Semester for connected apps",
            "connected_apps.semester",
            Lucide.CalendarRange,
            "Follows the semester picked in the app",
            trailing = { Text(apps.semesterId ?: "The newest", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface) },
        )
        GroupItem("Recent sign-ins", "connected_apps.sign_ins", Lucide.History, "Phones and the server signing in to VTOP", onClick = onSignIns, trailing = { Chevron() })
    }
}

@Composable
private fun Label(text: String) = Text(text, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)

private fun ttlText(secs: Long?) = when (secs) {
    null -> "Until password changes"
    86_400L -> "1 day"
    else -> "${secs / 86_400} days"
}

private fun sessionText(session: ServerSession) = when (session) {
    ServerSession.None -> "None kept yet"
    is ServerSession.Saved -> "Saved ${ago(session.at)} by ${when (session.by) {
        SessionSource.SERVER -> "the server"
        SessionSource.PHONE -> "a phone"
    }}"
}

private fun passwordText(storage: ServerStorage.OfflineSignIn): String {
    val vault = storage.vault
    val expires = vault.expiresAt?.let { "expires in ${((it - System.currentTimeMillis() / 1000) / 3600).coerceAtLeast(0)} h" } ?: "kept until your password changes"
    return listOfNotNull("Saved ${ago(vault.at)}", "with Gmail access".takeIf { vault.gmail }, expires).joinToString(" · ")
}
