package vitapmate

import android.app.Application
import android.content.ComponentCallbacks2
import androidx.work.Configuration
import vitapmate.data.AppCore
import vitapmate.ui.AvatarPhoto

/**
 * Custom [Application] enabling on-demand WorkManager initialization (so SQLite/Room and
 * WorkManager's thread pools never initialize on launches that do not use background sync) and
 * forwarding OS memory trim signals to Kotlin and Rust caches.
 */
class VitapmateApp : Application(), Configuration.Provider {
    override val workManagerConfiguration: Configuration
        get() = Configuration.Builder().build()

    @Suppress("DEPRECATION") // TRIM_MEMORY_RUNNING_* and TRIM_MEMORY_BACKGROUND still arrive on API 28-33.
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        val runningPressure = level in ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW..ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL
        val background = level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND
        if (runningPressure || background) {
            AppCore.trimMemory(background)
            if (background) AvatarPhoto.clearCache()
        }
    }
}
