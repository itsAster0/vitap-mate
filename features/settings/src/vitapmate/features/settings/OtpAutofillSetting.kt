package vitapmate.features.settings

import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import com.composables.icons.lucide.Forward
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Mail
import vitapmate.core.Forwarding
import vitapmate.core.ForwardingHint
import vitapmate.core.OtpSource
import vitapmate.data.Gmail
import vitapmate.ui.AppTheme
import vitapmate.ui.Chevron
import vitapmate.ui.GroupItem
import vitapmate.ui.MailForwarding
import vitapmate.ui.OtpAutofill
import vitapmate.ui.ago

@Composable
fun OtpAutofillSetting() {
    val env = LocalSettingsEnv.current
    var open by rememberSaveable { mutableStateOf(false) }
    val picked = OtpAutofill.state.selected()
    val forwarding = MailForwarding.status
    val account = Gmail.account
    val warning = otpWarning()
    val hint = warning ?: when (picked) {
        OtpSource.FORWARDING -> when (forwarding) {
            is Forwarding.Off -> "Mail forwarding · Not set up yet"
            is Forwarding.Waiting -> "Mail forwarding · finish setting up in Gmail"
            is Forwarding.On -> "Mail forwarding" + (forwarding.lastOtpAt?.let { " · last OTP ${ago(it)}" } ?: "")
        }
        OtpSource.GMAIL -> if (account == null) "Gmail · not connected yet" else "Gmail · ${account.email}"
    }
    GroupItem(
        "OTP auto-fill",
        "settings.otp_autofill",
        if (picked == OtpSource.GMAIL) Lucide.Mail else Lucide.Forward,
        hint,
        onClick = { open = true },
        trailing = { Chevron() },
        tone = if (warning != null) AppTheme.tones.warning else null,
    )
    if (open) env.otpAutofillSheet { open = false }
}

fun otpWarning(): String? = when (OtpAutofill.state.selected()) {
    OtpSource.FORWARDING -> (MailForwarding.status as? Forwarding.On)?.let { on ->
        when (on.hint) {
            is ForwardingHint.TypedOtp -> "Mail forwarding · Last OTP wasn't auto-filled — check your Gmail filter"
            null -> if (on.confirmation != null) "Mail forwarding · new confirmation in Gmail" else null
        }
    }
    OtpSource.GMAIL -> {
        val account = Gmail.account ?: return null
        val days = account.daysLeft
        when {
            account.needsReconnect -> "Gmail · reconnect needed"
            days != null && days <= 2 -> "Gmail · Reconnect in ${if (days == 0L) "<1 day" else "$days ${if (days == 1L) "day" else "days"}"}"
            else -> null
        }
    }
}
