package vitapmate.features.account

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextAlign
import com.composables.icons.lucide.Contact
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.core.ConsentAnswer
import vitapmate.core.ConsentAsk
import vitapmate.core.RegnoAnswer
import vitapmate.core.RegnoSharing
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.AppStore
import vitapmate.data.Consent
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.ui.AppTheme
import vitapmate.ui.GroupItem
import vitapmate.ui.ItemSwitch
import vitapmate.ui.MailForwarding
import vitapmate.ui.rememberHaptics
import vitapmate.ui.showToast
import vitapmate.ui.rememberAppSheetState
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.dp
import vitapmate.ui.Space
import vitapmate.ui.AppSheet

/**
 * Rust's active [ConsentAsk.Regno] as the "Share your registration number?" sheet: Share or Not now;
 * swiping it away is no answer. Test tags `regno.*`.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
fun RegnoSheet() {
    val request = AppStore.view.consent as? ConsentAsk.Regno ?: return
    val sheet = rememberAppSheetState()
    val scope = rememberCoroutineScope()
    val haptics = rememberHaptics()
    // The sheet slides away first, then Rust hears the answer.
    val answer = { given: ConsentAnswer ->
        if (given == ConsentAnswer.SHARE) haptics.confirm()
        scope.launch { sheet.hide() }.invokeOnCompletion { Consent.answer(request.flow, request.id, given) }
        Unit
    }
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    AppSheet({ Consent.answer(request.flow, request.id, ConsentAnswer.CANCEL) }, "regno.sheet", sheet, haptic = false) {
        // No taps through an overlay another app draws over the sheet (tapjacking).
        val view = LocalView.current
        DisposableEffect(view) { view.filterTouchesWhenObscured = true; onDispose {} }
        Column(
            Modifier.fillMaxWidth().padding(horizontal = Space.xl).padding(bottom = Space.xl),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier.padding(bottom = 16.dp).size(60.dp).background(tones.accent, MaterialShapes.Cookie7Sided.toShape()),
                Alignment.Center,
            ) { Icon(Lucide.Contact, null, Modifier.size(26.dp), tint = tones.onAccent) }
            Text(
                "Share your registration number?",
                Modifier.fillMaxWidth().semantics { heading() },
                style = MaterialTheme.typography.headlineSmall,
                color = scheme.onSurface,
                textAlign = TextAlign.Center,
            )
            Text(
                "It links you to the vitapmate server for connected apps, OTP auto-fill, notifications and server routes. Nothing else is sent.",
                Modifier.padding(top = 12.dp),
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Row(Modifier.padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val side = Modifier.weight(1f).heightIn(min = 48.dp)
                FilledTonalButton(
                    onClick = { answer(ConsentAnswer.NOT_NOW) },
                    modifier = side.testTag("regno.not_now"),
                    shapes = ButtonDefaults.shapes(RoundedCornerShape(24.dp, 10.dp, 10.dp, 24.dp)),
                    colors = ButtonDefaults.filledTonalButtonColors(scheme.surfaceContainerHighest, scheme.onSurface),
                ) { Text("Not now", maxLines = 1) }
                Button(
                    onClick = { answer(ConsentAnswer.SHARE) },
                    modifier = side.testTag("regno.share"),
                    shapes = ButtonDefaults.shapes(RoundedCornerShape(10.dp, 24.dp, 24.dp, 10.dp)),
                ) { Text("Share", maxLines = 1) }
            }
        }
    }
}

/**
 * Account: whether the server may know the registration number ([sharing], read by the page),
 * with a switch; [onChanged] reads it again after a change.
 */
@Composable
fun RegnoSharingSetting(sharing: RegnoSharing, onChanged: () -> Unit) {
    val scope = rememberCoroutineScope()
    val haptics = rememberHaptics()
    val on = sharing == RegnoSharing.SHARED
    val set = { share: Boolean ->
        haptics.toggle(share)
        scope.launch {
            val answer = if (share) RegnoAnswer.SHARE else RegnoAnswer.NOT_NOW
            val now = orNull { coreFlow("account.regno_set") { c, f -> c.setRegnoSharing(f, answer) } } ?: return@launch
            onChanged()
            // Turning sharing off moves forwarding to NeedsRejoin on disk; refresh the singleton now.
            AppScope.launch { MailForwarding.load("regno_set") }
            if (now == RegnoSharing.SHARED) {
                AppCore.keepForwarding { MailForwarding.load("keep") }
                AppCore.proveInBackground()
            } else {
                showToast("Not shared", "Server features stop on this phone until you share it again.")
            }
        }
        Unit
    }
    GroupItem(
        "Share registration number",
        "account.regno",
        Lucide.Contact,
        when (sharing) {
            RegnoSharing.SHARED -> "The server knows who you are, for its features"
            RegnoSharing.DECLINED -> "Not shared: server features are off"
            RegnoSharing.UNASKED -> "Not shared yet"
        },
        onClick = { set(!on) },
        trailing = { ItemSwitch(on, { set(it) }) },
        on = on,
    )
}
