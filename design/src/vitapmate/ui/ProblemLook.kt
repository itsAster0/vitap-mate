package vitapmate.ui

import androidx.compose.runtime.*
import androidx.compose.ui.graphics.vector.ImageVector
import com.composables.icons.lucide.CalendarRange
import com.composables.icons.lucide.CirclePause
import com.composables.icons.lucide.CloudOff
import com.composables.icons.lucide.Cookie
import com.composables.icons.lucide.KeyRound
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MailCheck
import com.composables.icons.lucide.ServerCrash
import com.composables.icons.lucide.ShieldX
import com.composables.icons.lucide.TriangleAlert
import vitapmate.data.ProblemKind

/** The one tone table for problems: banners, full-screen views and toasts all read it. */
@Composable
internal fun ProblemKind.look(): Pair<ImageVector, Tone> = AppTheme.tones.let { t ->
    icon to when (this) {
        ProblemKind.OFFLINE, ProblemKind.CONSENT_DENIED -> neutralTone
        ProblemKind.VTOP_DOWN, ProblemKind.FEATURE_PAUSED -> t.warning
        ProblemKind.SIGN_IN_NEEDED, ProblemKind.OTP_NEEDED, ProblemKind.SEMESTER_NEEDED, ProblemKind.INVITE_REQUIRED -> t.accentTone
        ProblemKind.OTP_REJECTED, ProblemKind.UNEXPECTED -> t.danger
    }
}

/** [look]'s tone for toasts: notices that only need a tap read as neutral, not as alarms. */
fun ProblemKind.toastTone(): ToastTone = when (this) {
    ProblemKind.OFFLINE, ProblemKind.CONSENT_DENIED, ProblemKind.SIGN_IN_NEEDED, ProblemKind.SEMESTER_NEEDED,
    ProblemKind.OTP_NEEDED, ProblemKind.INVITE_REQUIRED -> ToastTone.Neutral
    ProblemKind.VTOP_DOWN, ProblemKind.FEATURE_PAUSED -> ToastTone.Warning
    ProblemKind.OTP_REJECTED, ProblemKind.UNEXPECTED -> ToastTone.Error
}

/** The status badge silhouette for [look]'s tone (BadgeRole.Status: 0 Cookie9, 1 Sunny, 2 Burst, 3 circle). */
internal val ProblemKind.badgeVariant: Int get() = when (this) {
    ProblemKind.OFFLINE, ProblemKind.CONSENT_DENIED -> 3
    ProblemKind.VTOP_DOWN, ProblemKind.FEATURE_PAUSED -> 1
    ProblemKind.SIGN_IN_NEEDED, ProblemKind.OTP_NEEDED, ProblemKind.SEMESTER_NEEDED, ProblemKind.INVITE_REQUIRED -> 0
    ProblemKind.OTP_REJECTED, ProblemKind.UNEXPECTED -> 2
}

internal val ProblemKind.icon: ImageVector get() = when (this) {
    ProblemKind.OFFLINE -> Lucide.CloudOff
    ProblemKind.VTOP_DOWN -> Lucide.ServerCrash
    ProblemKind.SIGN_IN_NEEDED -> Lucide.KeyRound
    ProblemKind.OTP_NEEDED -> Lucide.MailCheck
    ProblemKind.OTP_REJECTED -> Lucide.ShieldX
    ProblemKind.SEMESTER_NEEDED -> Lucide.CalendarRange
    ProblemKind.CONSENT_DENIED -> Lucide.Cookie
    ProblemKind.INVITE_REQUIRED -> Lucide.Lock
    ProblemKind.FEATURE_PAUSED -> Lucide.CirclePause
    ProblemKind.UNEXPECTED -> Lucide.TriangleAlert
}

val LocalSignIn = staticCompositionLocalOf<(() -> Unit)?> { null }
