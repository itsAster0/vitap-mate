package vitapmate

import android.app.Application
import android.content.ComponentCallbacks2
import androidx.work.Configuration
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.Docs
import vitapmate.data.Foreground
import vitapmate.data.accountVersion
import vitapmate.ui.AvatarPhoto
import vitapmate.ui.MailForwarding
import vitapmate.ui.ProjectPictures

/**
 * Custom [Application] enabling on-demand WorkManager initialization (so SQLite/Room and
 * WorkManager's thread pools never initialize on launches that do not use background sync) and
 * forwarding OS memory trim signals to Kotlin and Rust caches.
 */
class VitapmateApp : Application(), Configuration.Provider {
    override fun onCreate() {
        super.onCreate()
        // Touch singleton Compose state holders on Main in the global snapshot before any
        // background worker or setContent snapshot can race with their <clinit>.
        AppStore.flow
        Docs.isLoaded
        Foreground.resumes
        PlayUpdate.blocked
        MailForwarding.busy
        accountVersion
    }

    override val workManagerConfiguration: Configuration
        get() = Configuration.Builder().build()

    @Suppress("DEPRECATION") // TRIM_MEMORY_RUNNING_* and TRIM_MEMORY_BACKGROUND still arrive on API 28-33.
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        val runningPressure = level in ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW..ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL
        val background = level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND
        if (runningPressure || background) {
            AppCore.trimMemory(background)
            if (background) {
                AvatarPhoto.clearCache()
                ProjectPictures.clearCache()
            }
        }
    }
}
