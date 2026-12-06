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
import vitapmate.data.AppStore
import vitapmate.data.Consent
import vitapmate.data.coreFlow
import vitapmate.data.orNull
import vitapmate.ui.AppSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.GroupItem
import vitapmate.ui.ItemSwitch
import vitapmate.ui.Space
import vitapmate.ui.rememberAppSheetState
import vitapmate.ui.rememberHaptics
import vitapmate.ui.showToast
import androidx.compose.foundation.background
import androidx.compose.ui.unit.dp

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
fun RegnoSheet() {
    val request = AppStore.view.consent as? ConsentAsk.Regno ?: return
    val sheet = rememberAppSheetState()
    val scope = rememberCoroutineScope()
    val haptics = rememberHaptics()
    // The sheet slides away first, then Rust hears the answer.
    val answer = { given: RegnoAnswer ->
        if (given == RegnoAnswer.SHARE) haptics.confirm()
        scope.launch { sheet.hide() }.invokeOnCompletion { Consent.answer(request.flow, request.id, ConsentAnswer.Regno(given)) }
        Unit
    }
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    AppSheet({ Consent.answer(request.flow, request.id, ConsentAnswer.Regno(RegnoAnswer.DISMISSED)) }, "regno.sheet", sheet, haptic = false) {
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
                "Needed to set up connected apps, OTP auto-fill and notifications with Vitap Mate. Nothing else is shared.",
                Modifier.padding(top = 12.dp),
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Row(Modifier.padding(top = 24.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                val side = Modifier.weight(1f).heightIn(min = 48.dp)
                Button(
                    { answer(RegnoAnswer.NOT_NOW) },
                    side.testTag("regno.not_now"),
                    variant = ButtonVariant.Tonal,
                ) { Text("Not now", maxLines = 1) }
                Button(
                    { answer(RegnoAnswer.SHARE) },
                    side.testTag("regno.share"),
                ) { Text("Share", maxLines = 1) }
            }
        }
    }
}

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
            if (now == RegnoSharing.SHARED) {
                AppCore.keepForwarding()
                AppCore.proveInBackground()
            } else {
                showToast("Not shared", "Connected apps and OTP auto-fill pause on this phone until you turn this back on.")
            }
        }
        Unit
    }
    GroupItem(
        "Share registration number",
        "account.regno",
        Lucide.Contact,
        when (sharing) {
            RegnoSharing.SHARED -> "Enabled for connected apps and OTP auto-fill"
            RegnoSharing.DECLINED -> "Off — connected apps and OTP auto-fill are disabled"
            RegnoSharing.UNASKED -> "Not shared yet"
        },
        onClick = { set(!on) },
        trailing = { ItemSwitch(on, { set(it) }) },
        on = on,
    )
}
