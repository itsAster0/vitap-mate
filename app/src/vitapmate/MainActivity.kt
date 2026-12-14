package vitapmate

import android.graphics.Color
import android.os.Build
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.view.View
import android.view.ViewTreeObserver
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
import vitapmate.core.AppPhase
import vitapmate.core.HandoverEvent
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.AppScope
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.core.PlatformCleanup
import vitapmate.data.offMain
import vitapmate.data.Foreground
import vitapmate.data.Settings
import vitapmate.features.account.CookieConsentDialog
import vitapmate.features.account.HandoverSheet
import vitapmate.features.account.RegnoSheet
import vitapmate.features.docs.MessImportHost
import vitapmate.features.docs.MessImport
import vitapmate.features.docs.messFeature
import vitapmate.features.settings.currentAppIcon
import vitapmate.features.settings.syncAppIconSplash
import vitapmate.core.ThemeMode
import vitapmate.platform.AndroidPlatformServices
import vitapmate.ui.Palette
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.AppTheme

class MainActivity : ComponentActivity() {
    private val openRequest = OpenRequest()

    override fun onCreate(savedInstanceState: Bundle?) {
        val startMs = SystemClock.uptimeMillis()
        AppCore.onPlatformCleanup = { kind ->
            when (kind) {
                PlatformCleanup.RESCHEDULE_BACKGROUND_SYNC -> BackgroundSync.apply(applicationContext)
                PlatformCleanup.STUDENT_FORGOTTEN,
                PlatformCleanup.MAIL_SOURCES_CHANGED,
                PlatformCleanup.CLEAR_WEB_VIEW_COOKIES -> {}
            }
        }
        // Starts core-init off Main: .so load, settings.json and legacy SharedPreferences migration
        // all run there before AppStore flips out of AppPhase.Booting.
        AndroidPlatformServices.attachActivity(this)
        AppCore.start(applicationContext)
        // Another student can only sign in from the app's screens: followed from here on.
        AppScope.launch { attempt { coreFlow("account.follow") { core, f -> core.followAccount(f) } } }
        super.onCreate(savedInstanceState)
        opened(intent)
        // Once: a recreated activity gets the same intent again.
        if (savedInstanceState == null) received(intent)
        val freshLaunch = savedInstanceState == null
        // Defer non-critical startup work until after the first frame so cold start stays lean.
        window.decorView.post {
            // Keeps the background job in step with the settings (an update can drop it), without
            // disturbing an existing periodic schedule on every launch.
            AppScope.launch {
                offMain("app", "background sync schedule") {
                    Settings.ensureLoaded(applicationContext)
                    BackgroundSync.apply(applicationContext, keepExisting = true)
                }
            }
            if (freshLaunch) {
                BackgroundSync.registerDebugTrigger(applicationContext)
                Push.watchHandovers(applicationContext)
                PlayUpdate.check(this)
                // An icon picked before the splash followed it.
                AppScope.launch { syncAppIconSplash(this@MainActivity, splashStyleOf(currentAppIcon(this@MainActivity))) }
            }
        }
        // Before the first frame (Android 15 is edge-to-edge anyway); the bars' icons follow the theme below.
        SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT).let { enableEdgeToEdge(it, it) }
        setContent {
            val hostActions = remember(this) { AndroidHostAppActions(this) }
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
            val designConfig = remember(s.designConfig) { DesignConfig.decode(s.designConfig) }
            AppTheme(
                dark = dark,
                palette = if (choice == Settings.WALLPAPER) null else Palette.entries.firstOrNull { it.name == choice } ?: Palette.Default,
                pureBlack = s.pureBlack,
                fontRes = hostActions.appFontRes,
                designConfig = designConfig,
                registry = appThemeRegistry,
            ) {
                // Every phone lays out as a 412 dp wide one, within 15% of its own display size;
                // the font size stays the user's, and tablets keep their own density.
                val config = LocalConfiguration.current
                val own = LocalDensity.current
                // Settings → Appearance → Display size scales that, or (System) leaves the phone's own.
                val density = remember(own, config.smallestScreenWidthDp, s.displaySize) {
                    val fitted = if (config.smallestScreenWidthDp >= 600) own.density else (own.density * config.smallestScreenWidthDp / 412f).coerceIn(own.density * 0.85f, own.density * 1.15f)
                    if (s.displaySize == 0) own else Density(fitted * s.displaySize / 100f, own.fontScale)
                }
                CompositionLocalProvider(
                    LocalHostAppActions provides hostActions,
                    LocalOpenRequest provides openRequest,
                    LocalDensity provides density,
                ) {
                    App()
                    MessImportHost { openRequest.screen = messFeature.id }
                    CookieConsentDialog()
                    RegnoSheet()
                    HandoverSheet()
                }
            }
        }
        if (Build.VERSION.SDK_INT >= 31) {
            // The splash stays until the first screen is ready, so it never gives way to an empty
            // window; past a second, the app's own loading state takes over.
            val content = findViewById<View>(android.R.id.content)
            content.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
                override fun onPreDraw(): Boolean {
                    val phase = AppStore.view.phase
                    val loading = phase is AppPhase.Booting || phase is AppPhase.LoadingAccount
                    if (loading && SystemClock.uptimeMillis() - startMs < SPLASH_HOLD_MS) return false
                    content.viewTreeObserver.removeOnPreDrawListener(this)
                    return true
                }
            })
            splashScreen.setOnExitAnimationListener(::openSplash)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        opened(intent)
        received(intent)
    }

    private fun received(intent: Intent?) {
        val uri = when (intent?.action) {
            Intent.ACTION_VIEW -> intent.data
            Intent.ACTION_SEND -> IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
            Intent.ACTION_SEND_MULTIPLE -> IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)?.firstOrNull()
            else -> null
        } ?: return
        // Only another app's content URI: a file:// path could point into the app's own files.
        if (uri.scheme != "content") return
        MessImport.shared(uri.toString())
    }

    private fun opened(intent: Intent?) {
        val open = intent?.getStringExtra(OPEN) ?: return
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
        intent.removeExtra(OPEN)
        openRequest.screen = open
    }

    companion object {
        const val OPEN = "open"
        const val OPEN_INBOX = "inbox"
        const val OPEN_SESSION_REQUEST = "session_request"
        const val ITEM = "item"
        const val EXPIRES_AT = "expires_at"
        private const val SPLASH_HOLD_MS = 1000L
    }

    override fun onStart() {
        // Before super: the screens it starts read whether the app is on screen.
        Foreground.started()
        super.onStart()
        Push.onForeground(applicationContext)
        AppScope.launch { CalendarSync.sync(applicationContext) }
        AppScope.launch { LiveUpdates.refresh(applicationContext, "live.start") }
    }

    override fun onResume() {
        super.onResume()
        AndroidPlatformServices.attachActivity(this)
        PlayUpdate.resume(this)
    }

    override fun onDestroy() {
        AndroidPlatformServices.detachActivity(this)
        super.onDestroy()
    }

    override fun onStop() {
        super.onStop()
        Foreground.stopped()
        AppScope.launch { Widgets.refresh(applicationContext) }
        AppScope.launch { LiveUpdates.refresh(applicationContext, "live.leave"); LiveUpdates.outings(applicationContext, "live.leave") }
        AppScope.launch { ClassMode.refresh(applicationContext, "classmode.leave") }
    }
}
