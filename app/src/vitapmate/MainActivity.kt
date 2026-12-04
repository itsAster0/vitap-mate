package vitapmate

import android.graphics.Color
import android.os.Build
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.unit.Density
import androidx.core.content.IntentCompat
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.withStarted
import kotlinx.coroutines.launch
import vitapmate.core.HandoverEvent
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.core.PlatformCleanup
import vitapmate.data.offMain
import vitapmate.data.Foreground
import vitapmate.data.Gmail
import vitapmate.data.Settings
import vitapmate.features.account.CookieConsentDialog
import vitapmate.features.account.HandoverSheet
import vitapmate.features.account.RegnoSheet
import vitapmate.features.docs.MessImportHost
import vitapmate.features.docs.MessImport
import vitapmate.features.docs.messFeature
import vitapmate.features.settings.AppIcon
import vitapmate.core.ThemeMode
import vitapmate.ui.MailForwarding
import vitapmate.ui.Palette
import vitapmate.ui.AppTheme
import kotlin.time.Duration.Companion.microseconds
import kotlin.time.Duration.Companion.milliseconds

class MainActivity : ComponentActivity() {
    private val openRequest = OpenRequest()

    override fun onCreate(savedInstanceState: Bundle?) {
        // Settings first: the core reads the developer settings when it starts.
        Settings.load(applicationContext)
        AppCore.onPlatformCleanup = { kind ->
            when (kind) {
                PlatformCleanup.RESCHEDULE_BACKGROUND_SYNC -> BackgroundSync.apply(applicationContext)
                PlatformCleanup.STUDENT_FORGOTTEN -> AppScope.launch { MailForwarding.load("forget_student") }
                PlatformCleanup.MAIL_SOURCES_CHANGED -> AppScope.launch {
                    MailForwarding.load("mail_sources")
                    attempt { coreFlow("gmail.account") { core, f -> Gmail.load(core, f) } }
                }
                PlatformCleanup.CLEAR_WEB_VIEW_COOKIES -> {}
            }
        }
        AppCore.start(applicationContext)
        // Another student can only sign in from the app's screens: followed from here on.
        AppScope.launch { attempt { coreFlow("account.follow") { core, f -> core.followAccount(f) } } }
        super.onCreate(savedInstanceState)
        opened(intent)
        // Once: a recreated activity gets the same intent again.
        if (savedInstanceState == null) received(intent)
        // Keeps the background job in step with the settings (an update can drop it).
        AppScope.launch { offMain("app", "background sync schedule") { BackgroundSync.apply(applicationContext) } }
        if (savedInstanceState == null) {
            BackgroundSync.registerDebugTrigger(applicationContext)
            Push.start()
            Push.watchHandovers(applicationContext)
            PlayUpdate.check(this)
        }
        // The splash leaves as soon as the first frame is drawn (nothing holds it): a quick fade
        // with the icon growing a little, even mid-animation.
        // An icon picked before the splash followed it.
        if (savedInstanceState == null) AppScope.launch { AppIcon.syncSplash(this@MainActivity, splashStyleOf(AppIcon.current(this@MainActivity))) }
        if (Build.VERSION.SDK_INT >= 31) {
            splashScreen.setOnExitAnimationListener { view ->
                view.iconView?.animate()?.scaleX(1.15f)?.scaleY(1.15f)?.setDuration(180)?.start()
                view.animate().alpha(0f).setDuration(180).withEndAction(view::remove).start()
            }
        }
        // Before the first frame (Android 15 is edge-to-edge anyway); the bars' icons follow the theme below.
        SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT).let { enableEdgeToEdge(it, it) }
        setContent {
            val s = Settings.current
            val dark = when (s.themeMode) {
                ThemeMode.SYSTEM -> isSystemInDarkTheme()
                ThemeMode.LIGHT -> false
                ThemeMode.DARK -> true
            }
            // Transparent bars whose icons follow the theme (the activity handles uiMode itself).
            DisposableEffect(dark) {
                val style = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark }
                enableEdgeToEdge(style, style)
                onDispose {}
            }
            val choice = s.colorChoice
            AppTheme(dark, if (choice == Settings.WALLPAPER) null else Palette.entries.firstOrNull { it.name == choice } ?: Palette.Default, s.pureBlack) {
                // Every phone lays out as a 412 dp wide one, within 15% of its own display size;
                // the font size stays the user's, and tablets keep their own density.
                val config = LocalConfiguration.current
                val own = LocalDensity.current
                // Settings → Appearance → Display size scales that, or (System) leaves the phone's own.
                val fitted = if (config.smallestScreenWidthDp >= 600) own.density else (own.density * config.smallestScreenWidthDp / 412f).coerceIn(own.density * 0.85f, own.density * 1.15f)
                val density = if (s.displaySize == 0) own else Density(fitted * s.displaySize / 100f, own.fontScale)
                CompositionLocalProvider(LocalOpenRequest provides openRequest, LocalDensity provides density) {
                    App()
                    MessImportHost { openRequest.screen = messFeature.id }
                    CookieConsentDialog()
                    RegnoSheet()
                    HandoverSheet()
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        opened(intent)
        received(intent)
    }

    /** A file shared with (or opened in) the app: read as a mess menu, else kept in Docs. With several, the first. */
    private fun received(intent: Intent?) {
        val uri = when (intent?.action) {
            Intent.ACTION_VIEW -> intent.data
            Intent.ACTION_SEND -> IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
            Intent.ACTION_SEND_MULTIPLE -> IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)?.firstOrNull()
            else -> null
        } ?: return
        // Only another app's content URI: a file:// path could point into the app's own files.
        if (uri.scheme != "content") return
        MessImport.shared(uri)
    }

    /** A change notification ([OPEN_INBOX]) or a launcher shortcut (a feature id) was tapped: the shell opens it. */
    private fun opened(intent: Intent?) {
        val open = intent?.getStringExtra(OPEN) ?: return
        // A connected app's session request from the notification: asked once the app shows.
        if (open == OPEN_SESSION_REQUEST) {
            val requestId = intent.getStringExtra(ITEM) ?: return
            val expiresAtMs = intent.getLongExtra(EXPIRES_AT, -1L).takeIf { it > 0L }
            intent.removeExtra(OPEN)
            intent.removeExtra(ITEM)
            intent.removeExtra(EXPIRES_AT)
            lifecycleScope.launch {
                lifecycle.withStarted {}
                Push.handover(applicationContext, HandoverEvent.Tapped(requestId, expiresAtMs))
            }
            return
        }
        openRequest.screen = open
    }

    companion object {
        const val OPEN = "open"
        const val OPEN_INBOX = "inbox"
        const val OPEN_SESSION_REQUEST = "session_request"
        const val ITEM = "item"
        const val EXPIRES_AT = "expires_at"
    }

    override fun onStart() {
        // Before super: the screens it starts read whether the app is on screen.
        Foreground.started()
        super.onStart()
        Push.onForeground(applicationContext)
        // The calendar from the cache, if it is on.
        AppScope.launch { CalendarSync.sync(applicationContext) }
    }

    override fun onResume() {
        super.onResume()
        PlayUpdate.resume(this)
    }

    override fun onStop() {
        super.onStop()
        Foreground.stopped()
        // Picks up a timetable, attendance or exams refreshed in the app.
        AppScope.launch { Widgets.refresh(applicationContext) }
        // And outing pages fetched in it; the class update follows a changed timetable.
        AppScope.launch { LiveUpdates.refresh(applicationContext, "live.leave"); LiveUpdates.outings(applicationContext, "live.leave") }
        AppScope.launch { ClassMode.refresh(applicationContext, "classmode.leave") }
    }
}
